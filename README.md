# OpenGrammar-RS

A Rust-native reimplementation of LanguageTool's API-facing compute engine,
aiming for LanguageTool XML/resource/test compatibility and equivalent
`/v2/check` output — with **no Java dependency at runtime**.

Out of scope by design: AI/LLM correction, desktop apps, LibreOffice
integration, JVM embedding, and any Java subprocess in the shipped server or
libraries. The upstream Java codebase is used as a read-only reference for
rules, resources, and tests, and as a comparison target for the dev-only
compatibility tool (see [og-compat](#og-compat-dev-cli) below).

## Status

Work in progress, measured against a frozen upstream revision (below).
The workspace has **12 crates** (including the `og-bench` measurement
harness), MSRV 1.95 / edition 2024, and **48 `ENGINE_CODES`
entries covering 35 short language codes / 45 canonical engines**. Per-language
pinned example suites are the parity ledger; see the
[living compatibility matrix](docs/compatibility-matrix.md) for measured
ceilings and residues per language, and [docs/rust-plan.md](docs/rust-plan.md)
for the master plan/history. Java-vs-Rust comparison is done with the
`og-compat` dev CLI (below) and the benchmarks workflow, not yet as a gating
golden diff in CI.

## Workspace layout

12 crates, layered bottom-up (dependency direction: `↑` depends on):

```text
og-core (leaf, no internal deps)
  ↑
og-xml, og-tokenizer, og-tagger, og-spell, og-languagemodel (mid-level)
  ↑
og-rules, og-langs (composition)
  ↑
og-api (og-server), og-test-runner, og-compat (integration / dev tooling)
og-bench (measurement harness, golden signatures in crates/og-bench/golden/)
```

## Build, test, run

Fetch LanguageTool resources first (see the next section): in a fresh
checkout `og-langs` embeds upstream `.txt`/`.csv` resources at compile time,
so it does not compile until at least those files are present.

```sh
cargo build --workspace
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
```

Run the HTTP server (binary `og-server` from the `og-api` crate, listens on
port **8081**):

```sh
cargo run -p og-api
curl -s "http://localhost:8081/v2/check?text=teh+house&language=en-US"
```

If no resource root is found at runtime the server still starts, but
data-backed rules degrade and engines shrink; tests that need real resources
self-skip where a suite declares that behaviour (some suites instead require
the fetched tree — CI fetches it, see below).

## LanguageTool resources

Rules and dictionaries are loaded at runtime from the upstream LanguageTool
Java resources. Two supported ways to provide them:

1. **A checkout at the frozen revision** (below), discovered relative to the
   working directory.
2. **Release language packs** published by
   [`.github/workflows/resources.yml`](.github/workflows/resources.yml):
   `langpack-core.tar.gz` (always required — sentence segmentation/SRX and
   core resources) plus one `langpack-<lang>.tar.gz` per language (or
   `langpack-all.tar.gz` for everything). Unpack at the repo root so the
   packs land under `./languagetool/`:

   ```sh
   tar -xzf langpack-core.tar.gz
   tar -xzf langpack-en.tar.gz   # plus any other languages you check
   ```

### Resource-root discovery

`find_lt_resource_dir()` (in `og-langs`) resolves the language-modules root
in this order:

1. The `OG_LT_RESOURCE_ROOT` environment variable, **if valid**: it must
   point at a *modules root* — the directory containing the per-language
   module directories — validated by probing for
   `<root>/en/src/main/resources/org/languagetool/resource/en`. An unpacked
   pack root (`./languagetool/`) is therefore **not** a valid value; use
   `./languagetool/languagetool-language-modules`. Empty/invalid values fall
   through to the default candidates without panicking.
2. `languagetool/languagetool-language-modules`
3. `../languagetool/languagetool-language-modules`
4. `../../languagetool/languagetool-language-modules`
5. `../languagetool-language-modules`
6. `../../languagetool-language-modules`
7. The `og-langs` manifest-relative `../../languagetool/languagetool-language-modules`

`find_lt_core_resource_dir()` now also honours the environment: it first
checks the optional `OG_LT_CORE_RESOURCE_ROOT`, then derives the core
resource dir as the sibling `languagetool-core/` of a valid
`OG_LT_RESOURCE_ROOT` modules root, then falls back to CWD-relative
`../../languagetool/languagetool-core/...` and manifest-relative
candidates. `og-test-runner` resolves resources through these finders
rather than any hardcoded host path.

### Frozen upstream revision

Single source of truth: `LT_FROZEN_REF` in
[`.github/workflows/release.yml`](.github/workflows/release.yml), currently
`2c9b51ea0746c341fd7edabfc753b1cff1f516c7` (`v6.8-874`). All parity claims
are made against that revision only, so replicate it with a clean fetch —
a dirty or diverged checkout invalidates parity claims:

```sh
git clone https://github.com/languagetool-org/languagetool.git languagetool
git -C languagetool checkout 2c9b51ea0746c341fd7edabfc753b1cff1f516c7
```

CI workflows use a blobless sparse fetch at the same ref instead of a full
clone (see `release.yml`); the result must be the same tree at the same
commit.

## API surface

| Endpoint | Notes |
|---|---|
| `POST/GET /v2/check` | LT-shaped matches. `language=auto` is widened to all 35 engine-backed short codes (over the 29 fallback languages the detector loads today; see the compatibility matrix). `extendedSentenceRanges` is populated, with Java camelCase `detectedLanguages`. User words (below) suppress spelling matches. |
| `GET /v2/languages` | Engine-backed language list. |
| `GET /v2/version` | Server version. |
| `GET /v2/info` | Software info (`OpenGrammar`). |
| `GET /v2/maxtextlength` | Advertised maximum text length (100,000). |
| `GET /v2/configinfo` | Java shape requiring `?language=`; software name is `OpenGrammar`, `locQualityIssueType` uses lower-case issue-type strings, and `minToCheckParagraph` / office flags / `ruleOptions` are omitted. |
| `GET /v2/words`, `POST /v2/words`, `DELETE /v2/words`, `POST /v2/words/add`, `POST /v2/words/delete` | Anonymous, in-memory per-process user-word store (not persisted), default `limit=10`, with checker-level spelling suppression. |
| `GET /v2/users/me` | Anonymous non-premium stub (`id: 0`); Java requires Basic Auth against a user database. |

Full parity/deviation detail for every endpoint is in
[docs/compatibility-matrix.md](docs/compatibility-matrix.md).

## og-compat dev CLI

`og-compat` is a dev-only comparison tool (never linked into `og-server`):

```sh
cargo run -p og-compat -- check    --rust-url http://127.0.0.1:8081 --language en-US --text "teh house"
cargo run -p og-compat -- compare  --rust-url http://127.0.0.1:8081 --java-lt <languagetool.jar> --language en-US --input fixtures/en/common_errors.txt
cargo run -p og-compat -- fixtures --rust-url http://127.0.0.1:8081
cargo run -p og-compat -- record   --rust-url http://127.0.0.1:8081
```

- `check`: run one text against the Rust server and print matches.
- `compare`: run the same input against Rust and Java LT and diff rule id,
  message, offset, length, replacements, and category.
- `fixtures`: replay `fixtures/en/*.txt` (common errors, whitespace) against
  recorded `*.expected_rust.json` goldens.
- `record`: (re)record Rust goldens for those fixtures.

Dev-only exception: `og-compat compare --java-lt` may spawn a local Java 17+
LanguageTool server (`org.languagetool.server.HTTPServer`) for comparison;
`og-server` never does. `--java-lt` therefore requires a local Java 17+
runtime and LanguageTool jar.

## CI

- [`.github/workflows/ci.yml`](.github/workflows/ci.yml) — fmt, clippy, and
  workspace tests on every push/pull request (LanguageTool resources are
  fetched first; compilation needs them).
- [`.github/workflows/benchmarks.yml`](.github/workflows/benchmarks.yml) —
  manual Java-vs-Rust performance runs.
- [`.github/workflows/release.yml`](.github/workflows/release.yml) — release
  builds of `og-server`; also the source of truth for `LT_FROZEN_REF`.
- [`.github/workflows/resources.yml`](.github/workflows/resources.yml) —
  publishes the language resource packs described above.

## Documentation and license

- Master plan/history: [docs/rust-plan.md](docs/rust-plan.md)
- Living parity ledger: [docs/compatibility-matrix.md](docs/compatibility-matrix.md)
- Per-suite attribution/run notes: [docs/attributions/](docs/attributions/)
- Frozen historical audit snapshot: [docs/rust-audit.md](docs/rust-audit.md)

LGPL-2.1 — see [LICENSE](LICENSE). This project reimplements and reads
resources from LanguageTool, which is also licensed LGPL-2.1+ (upstream
`languagetool/COPYING.txt`).
