# Compatibility Matrix

Last consolidated: 2026-12-12. This is the **living parity ledger** — update
this file in the same change as any parity-changing code or pin change.
[docs/rust-plan.md](rust-plan.md) is the master plan/history and is updated
rarely; [docs/rust-audit.md](rust-audit.md) is a frozen 2026-05-27 snapshot
and is not maintained.

Frozen upstream: `LT_FROZEN_REF = 2c9b51ea0746c341fd7edabfc753b1cff1f516c7`
(`v6.8-874`) in `.github/workflows/release.yml`. All parity claims below are
against that revision, with a clean checkout at that ref (see
[README](../README.md)).

Terminology: **48 `ENGINE_CODES`** entries cover **35 short language codes**
deduped to **45 canonical engines** (variants share a base engine).

## 1. Language modules

Status per language is the pinned example-suite result at the frozen
revision, not an invented percentage. Languages not listed with a count are
tracked by their in-code pinned suites and the run notes under
[docs/attributions/](attributions/); update this table when a pin changes.

| Language | Pinned example suite | Notes |
|---|---|---|
| en | 21,314/21,314 | At ceiling. |
| de | 10,500/10,500 x2 | At ceiling. |
| pt-PT | 3,551/3,554 | 482/482 main; 3,069/3,072 antipatterns. |
| pt grammar | 5,534/5,539 | Portuguese grammar suite (main rules). |
| pt style | 3,713/3,713 | Portuguese style suite, at ceiling. |
| ca | 25,258/25,745 | 479 dict-excluded, 8 surface residues. +69 vs the old pin = +27 baseline/Wave-1 drift + +42 Wave-2 (DONARSELI_BE 29 + GERUNDI_POSTERIORITAT 13 leaving the failure list). Remaining FindSuggestions* / NumberInWord dict-blocked on the absent `ca-ES_spelling.dict`. DA/AnyDet keep-match-on-missing-reading divergence: where Java throws and drops the match, the Rust determiner-suggest filters keep the match with XML suggestions (documented divergence, pinned by unit test). It follows a single-variant ca design: one rule set serves ca-ES and ca-ES-valencia, so DonarseliBe always uses the ca-ES form and no valencia/balear rule sets are wired. Sub-attribution of the +69 (vs +42 Wave-2-only) is recorded here and in the commit history so the pin bump is traceable. |
| fr | 15,260/15,293 | |
| sv | zero residue | |
| sl | zero residue | |
| el | zero residue | Greek grammar suite; see the data-blocked spellers row for el spelling. |
| ga | zero residue | |
| zh | 3,721/3,730 | |
| lt, be, crh, ga-IE, el (spellers) | data-blocked | Spelling dictionaries absent (lt/be/crh/ga-IE/el data-blocked spellers): engines exist, spelling data does not, so those spellers cannot reach parity until the upstream binary dictionaries are present. |

In short: sv/sl/el/ga zero residue on their pinned grammar suites at
consolidation; en, de and pt style are at their ceilings.

## 2. Detection (`language=auto`)

- `language=auto` is widened to **all 35 engine-backed short codes**,
  derived from `ENGINE_CODES` at handler level (previously only `en`/`de`).
- The detector actually loaded today is the **29 loaded LT fallback
  languages** (the hardcoded `common_words.txt` fallback list). All 29 are
  engine-backed, which is what makes the widening safe under today's
  winner-filter semantics: the global best is computed, the 0.9 softmax
  confidence gate is applied, and the winner is then checked against the
  supported set. There is no silent English fallback — undetectable or
  low-confidence text still returns 400.
- There are **70 profile files on disk** in `lang-profiles/`, of which **36
  are profile-only without engines** (the remaining 34 files cover 33 engine
  short codes, with zh via zh-CN and zh-TW; crh and eo have no profile file)
  (detectable in principle, but with no engine to check with). The bundled
  `lang-profiles/` loading currently
  loads zero profiles (filename-suffix and `lang`/`name` key mismatches),
  so engine codes without a fallback profile (e.g. ja, is, km, lt, ml, eo)
  cannot yet be auto-detected even though explicit `language=` works.
- Follow-up (Phase 2, not yet done): fix bundled `lang-profiles/` loading
  (extensionless filenames, `name` key, `zh-CN`/`zh-TW` normalisation to
  `zh`) and replace winner-filtering with a **restricted argmax** over the
  supported set only. Until then, do not claim auto-detection coverage
  beyond the 29 fallback languages.

## 3. Core pipeline parity

| Area | Rust OG today |
|---|---|
| Sentence splitting / SRX | SRX rules exist (`og-tokenizer/src/srx.rs`) and are loaded from core resources; the `langpack-core` pack is required for sentence segmentation. |
| Tokenizer | Word tokenization with contraction handling and offset preservation, used by every engine. |
| POS tagging / OpenNLP | Dictionary taggers load upstream dictionaries per language; an OpenNLP-style chunker exists in `og-tagger` (see chunking row). |
| Disambiguation / `<unify>` | XML disambiguator runs before grammar rules, and the `<unify>` runtime exists in the pattern-rule engine. |
| XML entity resolution | Shared `og-xml::RuleEntityResolver` promoted into `og-xml` (formerly pt-local): Java-faithful, `.ent`-only resolution used when compiling grammar/style/custom rule files, so entity-dependent rules (e.g. pt) resolve through the shared code path. |
| Chunking | OpenNLP chunker present (`og-tagger/src/opennlp.rs`), feeding chunk-aware pattern matching. |
| Spelling / Hunspell / Morfologik | Morfologik dictionary lookup plus Hunspell `.dic`/`.aff` parsing in `og-spell`; native spellers for de, ru (Yo), ast, br, da, eo, is, ml, nl, pl and the generic `SpellingCheckRule`. Data-blocked exceptions are listed in section 1 (lt/be/crh/ga-IE/el). |
| Pattern rules | XML `grammar.xml`, plus `style.xml` and `grammar_custom.xml` loaded by the engine; token matching with POS/inflection/skip/min-max, antipatterns with immunisation, markers, backreferences, suggestion transforms, `<unify>`, and Java RuleFilter ports (including the Catalan Wave 1 + Wave 2 filters and the Portuguese shared resolver wiring). |
| Native rules | Generic rules in `og-rules` plus per-language native ports in `og-langs`; counts are tracked by the pinned example suites in section 1 rather than a separate percentage. |
| N-gram language model | `og-languagemodel` provides a count-based n-gram model, but the published langpacks currently ship no n-gram data, so n-gram-dependent rules stay inert on packs alone (matching Java, where those rules need a configured n-gram index). |

## 4. API endpoint parity

| Endpoint | Parity / deviations |
|---|---|
| `POST/GET /v2/check` | Working, LT-shaped matches. `language=auto` widened as in section 2. `extendedSentenceRanges` is **populated** with Java camelCase `detectedLanguages` (renamed from snake_case `detected_languages` — a breaking output rename for snake_case consumers). `RuleMatchRule.sourceFile` is populated for XML rules (native rules omit it). `RuleMatchRule.isPremium` exists internally with skip-if-false serialisation (Java non-premium builds omit the field). `group` / `tags` / `tempOff` / `confidence` are absent. `enabledOnly` and additive `enabledRules`: **open question** pending Java comparison via `og-compat compare` — HEAD core semantics are restrictive (`enabledRules` restricts to the listed set; there is no `enabledOnly` parameter), the fork emulated additive API semantics with a two-pass merge, and blind restoration is explicitly not done until the Java server behaviour is measured. |
| `GET /v2/languages` | Working; derived from the 48 `ENGINE_CODES`. |
| `GET /v2/version` | Working. |
| `GET /v2/info` | Working; software name `OpenGrammar` (same name used by `configinfo`). |
| `GET /v2/maxtextlength` | Working (advertised limit 100,000). |
| `GET /v2/configinfo` | Java shape, but requires `?language=` (missing/unknown language is a 400). Deviations from Java: software name is `OpenGrammar`; a lower-case `locQualityIssueType` value (OG issue-type strings) rather than Java enum names; `minToCheckParagraph`, the office flags, and `ruleOptions` are omitted. `isDictionaryBasedSpellingRule` is wired across `SpellingCheckRule`, the German speller, the Russian-Yo speller and the other native spellers (ast, br, da, eo, is, ml, nl, pl), and `rule_infos()` also derives the flag from the rule id. |
| `GET /v2/words`, `POST /v2/words`, `DELETE /v2/words`, `POST /v2/words/add`, `POST /v2/words/delete` | Anonymous, in-memory per-process store — **not persisted**, no per-user/per-dictionary scope (Java uses a database + auth). Default `limit=10` (the Java default; changed from the fork's "all"). Batch mode (`mode=batch`): add reports `added: true`, delete returns `any_removed` (false when no listed word existed — matching Java `deleteWordBatch`). Both fork REST routes (`/v2/words`) and Java routes (`/v2/words/add|delete`) are served. Suppression is checker-level: exact/case-insensitive matching against the span text (a deliberate small widening over Java's per-token lookup), covering `SPELLING_RULE`, `MORFOLOGIK_RULE*`, `*_SPELLING_RULE`, `HUNSPELL*` and `*_SPELLER_RULE`. Suppression runs after overlap filtering, so a grammar match already dropped by overlap with a later-suppressed spelling match is not resurrected (narrow ordering divergence from Java, which filters at rule level). |
| `GET /v2/users/me` | Anonymous non-premium stub (always `id: 0`, `isPremium: false`, `isAnonymous: true`). Java requires Basic Auth against a user database (`UserInfoEntry`/`ExtendedUserInfo`); accounts, auth and DB are out of scope for this auth-less local server. |
| `OG_LT_RESOURCE_ROOT` (env, not an endpoint) | Honoured by `find_lt_resource_dir()` as the first resolution step, but it expects a **modules root** containing the `en` probe directory (`<root>/en/src/main/resources/org/languagetool/resource/en` must be a directory) — the unpacked `./languagetool/` pack root is silently invalid and falls through to the default candidates. The core-dir lookup (`find_lt_core_resource_dir()`) now also honours the env: it checks the optional `OG_LT_CORE_RESOURCE_ROOT`, then derives the core dir as the sibling `languagetool-core/` of a valid `OG_LT_RESOURCE_ROOT`, then CWD-relative and manifest-relative candidates. |

## 5. Test & compatibility

| Item | Where / caveat |
|---|---|
| CI test workflow | [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) runs fmt, clippy, and workspace tests. It sits alongside [benchmarks](../.github/workflows/benchmarks.yml), [release](../.github/workflows/release.yml) and [resources](../.github/workflows/resources.yml); LanguageTool resources are fetched at `LT_FROZEN_REF` before building, because `og-langs` embeds upstream `.txt`/`.csv` files at compile time. |
| `og-compat` CLI | Dev-only `check` / `compare` / `fixtures` / `record` commands (see [README](../README.md)). Java 17+ is required only for `compare --java-lt`, which may spawn a local Java LanguageTool server — the dev-tooling carve-out to the "no Java subprocess" rule; `og-server` never spawns Java. |
| Fixtures | `fixtures/en/` holds `common_errors.txt` and `whitespace.txt` with re-recorded `*.expected_rust.json` goldens in the current camelCase shape; the in-process golden-fixtures test self-skips without resources. |
| Bench goldens | `og-bench/golden/` (`clean.json`, `err.json`, `multi.json`) are the golden-signature canary for the measurement harness. |
| Known skip caveat | `og-test-runner` now resolves resources through `og_langs::engine::find_lt_resource_dir()`/`find_lt_core_resource_dir()` (including `OG_LT_RESOURCE_ROOT` derivation and manifest-relative fallbacks) rather than any hardcoded host path, so its real-grammar tests run on CI and other hosts the same way `og-langs` suites do. |

## 6. Performance

Performance work lives in the `og-bench` crate (build/match/dictionary
timings and the golden signatures above) and is exercised manually through
[`.github/workflows/benchmarks.yml`](../.github/workflows/benchmarks.yml).
No benchmark numbers are copied into this file — they stale immediately;
run the harness at the frozen revision for current figures.
