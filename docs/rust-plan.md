# Progress (updated 2026-12-12)

The living parity ledger is [compatibility-matrix.md](compatibility-matrix.md);
[rust-audit.md](rust-audit.md) is a frozen 2026-05-27 snapshot kept for
history and superseded by the matrix for all current claims.

**Frozen upstream revision:** `LT_FROZEN_REF = 2c9b51ea0746c341fd7edabfc753b1cff1f516c7`
(`v6.8-874`), source of truth in [release.yml](../.github/workflows/release.yml).
Parity claims are against that revision only; a local `languagetool/`
checkout must be clean at that ref (see [README](../README.md)).

| Phase | Status | Evidence |
|-------|--------|----------|
| 0 — Source audit | Done, maintained | Frozen pin above; living ledger in compatibility-matrix.md; per-suite run notes under [attributions/](attributions/) |
| 1 — Rust API shell | Done | Full route table in section 9 and in the matrix section 4 (check, languages, version, info, maxtextlength, configinfo, words, users/me) |
| 2 — Core text model | Done | `og-core` types plus Checker pipeline; `extendedSentenceRanges` populated; `RuleMatchRule.sourceFile` and `isPremium` present; `CheckRequest.user_words` suppression with empty-input oracle test |
| 3 — Tokenizer | Done | SRX sentence splitting in `og-tokenizer/src/srx.rs` plus offset-preserving word tokenization; core pack required (matrix section 3) |
| 4 — XML parser | Done | `grammar.xml`, `style.xml`, `grammar_custom.xml` and disambiguation loaded by the engine; shared `og-xml::RuleEntityResolver` promoted into `og-xml` |
| 5 — Pattern rule engine | Working | Full token matching including `<unify>` runtime at `pattern_rule.rs`, antipatterns, markers and Java filter ports; measured by the pinned suites in matrix section 1 |
| 6 — Spellchecker | Working | Morfologik lookup plus Hunspell `.dic`/`.aff` in `og-spell`; data-blocked spellers lt, be, crh, ga-IE and el listed in matrix section 1 |
| 7 — POS/morphology | Working | Per-language dictionary taggers loading upstream dictionaries; OpenNLP chunker in `og-tagger/src/opennlp.rs` |
| 8 — Disambiguation | Working | XML disambiguator across languages, with the `<unify>` feature runtime (not a stub) |
| 9 — Native rule ports | Working | Generic rules in `og-rules` plus per-language ports in `og-langs`; evidence is the pinned suites and attribution notes, tracked in matrix section 1 |
| 10 — Language modules | Working | 48 `ENGINE_CODES` / 35 short codes / 45 canonical engines; measured ceilings in matrix section 1 (en and de at ceiling, pt/ca/fr/zh pinned, sv/sl/el/ga zero residue) |
| 11 — Test suite parity | Working | Pinned per-language example suites; restored `og-compat` CLI plus `fixtures/en/` goldens; `og-bench/golden/` canary; CI test workflow alongside benchmarks/release/resources (matrix section 5) |
| 12 — Performance | Working | `og-bench` harness and benchmarks workflow; perf campaign PRs #14-17; no stale numbers are copied here (matrix section 6) |

**Workspace:** 12 crates — `og-core`, `og-api`, `og-xml`, `og-rules`,
`og-spell`, `og-tokenizer`, `og-tagger`, `og-languagemodel`, `og-langs`,
`og-test-runner`, `og-compat`, `og-bench`.

---

Understood. Pure plan:

```txt
Goal:
Rewrite LanguageTool compute/API engine in Rust.

No AI.
No product extension plan.
No desktop.
No LibreOffice.
No Java runtime.
No Java wrapper.
No custom simplified clone as the final goal.

Success = Rust engine passes LanguageTool-compatible tests and produces equivalent /v2/check output.
```

LanguageTool’s actual API target is mainly `/v2/check`; their public API docs describe that as the proofreading endpoint. ([dev.languagetool.org][1]) Their development docs also confirm the important internal model: XML `grammar.xml` rules plus Java `Rule.match(AnalyzedSentence)` rules for logic that cannot be expressed in XML. ([dev.languagetool.org][2])

# 1. Rewrite scope

You rewrite this compute path:

```txt
/v2/check request
  ↓
language selection
  ↓
text normalization / markup handling
  ↓
sentence splitting
  ↓
tokenization
  ↓
part-of-speech / morphology analysis
  ↓
disambiguation
  ↓
XML pattern rules
  ↓
native rule classes
  ↓
spellchecking
  ↓
suggestions
  ↓
RuleMatch output
  ↓
LanguageTool-compatible JSON
```

You do **not** rewrite:

```txt
LibreOffice integration
desktop GUI
browser extension
website
Java embedding API
old integrations
non-checking product code
```

LanguageTool’s own repo README describes it as proofreading software for English, Spanish, French, German, Portuguese, Polish, Dutch, and 20+ other languages, so “all languages” means you are committing to a language-module rewrite, not just an English engine. ([GitHub][3])

# 2. Rust workspace layout

```txt
opengrammar-rs/
  crates/
    og-core/
    og-api/
    og-xml/
    og-rules/
    og-spell/
    og-tokenizer/
    og-tagger/
    og-languagemodel/
    og-langs/
    og-test-runner/
    og-compat/
    og-bench/
```

## `og-core`

Core shared types:

```txt
Language
Document
Sentence
Token
AnalyzedToken
AnalyzedTokenReadings
AnalyzedSentence
Rule
TextLevelRule
RuleMatch
SuggestedReplacement
Category
IssueType
```

This crate replaces LanguageTool’s core checking abstractions such as `JLanguageTool`, `Rule`, `RuleMatch`, `AnalyzedSentence`, and `AnalyzedTokenReadings`. The current Java `JLanguageTool.java` imports and wires together markup handling, language models, rules, pattern rules, spelling rules, and analyzed text objects, which is the area your Rust core must replace. ([GitHub][4])

## `og-api`

Rust HTTP server.

```txt
POST/GET /v2/check
GET      /v2/languages
GET      /v2/version
GET      /v2/info
GET      /v2/maxtextlength
GET      /v2/configinfo
GET      /v2/words
POST     /v2/words
DELETE   /v2/words
POST     /v2/words/add
POST     /v2/words/delete
GET      /v2/users/me
```

Keep `/v2/check` response compatible with LanguageTool.

## `og-xml`

LanguageTool XML parser and compiler.

Handles:

```txt
grammar.xml
style.xml
disambiguation.xml
grammar_custom.xml
categories
rulegroups
rules
patterns
tokens
exceptions
antipatterns
suggestions
examples
regexp
case_sensitive
skip
min/max
inflected
postags
```

LanguageTool supports `grammar_custom.xml` alongside `grammar.xml`, using the same XML syntax and non-conflicting rule IDs, so your loader should support that too. ([dev.languagetool.org][5])

Update (2026-12-12): `style.xml` and `grammar_custom.xml` are loaded by the engine alongside `grammar.xml`. The shared `og-xml::RuleEntityResolver` (`crates/og-xml/src/entity_resolver.rs`, promoted from the former Portuguese-local resolver) provides Java-faithful `.ent`-only entity resolution for compiled rule files. The `<unify>` runtime is implemented in the pattern-rule engine.

## `og-rules`

Native Rust equivalent of Java rule classes.

This replaces Java rules like:

```txt
SpellingCheckRule
TextLevelRule
PatternRule
language-specific Rule subclasses
```

LanguageTool docs explicitly say rules that cannot be expressed in XML are written by extending Java `Rule` and implementing `match(AnalyzedSentence)`, or `TextLevelRule` for rules not working on the sentence level. ([dev.languagetool.org][2])

Your Rust equivalent:

```rust
pub trait Rule: Send + Sync {
    fn id(&self) -> &str;
    fn match_sentence(&self, sentence: &AnalyzedSentence, ctx: &RuleContext) -> Vec<RuleMatch>;
}

pub trait TextLevelRule: Send + Sync {
    fn id(&self) -> &str;
    fn match_text(&self, doc: &AnalyzedDocument, ctx: &RuleContext) -> Vec<RuleMatch>;
}
```

## `og-spell`

Rust replacement for LanguageTool spellchecking.

Responsibilities:

```txt
dictionary loading
ignore words
compound handling
suggestions
word frequency ranking
language-specific spelling rules
```

Update (2026-12-12): Morfologik dictionary lookup and Hunspell `.dic`/`.aff` parsing both exist in this crate (`og-spell/src/hunspell.rs`), plus the German and other native spellers wired by the engine.

## `og-tokenizer`

Sentence splitting and tokenization.

Responsibilities:

```txt
sentence boundary detection
word tokenization
punctuation tokenization
URL/email detection
abbreviation handling
offset preservation
```

LanguageTool’s own older technical description is basically: take plain text, split into sentences, split sentences into words, find POS tags/base forms, then match analyzed sentences against patterns and Java rules. ([Daniel Naber][6])

Update (2026-12-12): SRX sentence splitting exists (`og-tokenizer/src/srx.rs`) and is fed by core resources; see the pipeline table in the compatibility matrix.

## `og-tagger`

POS tagging and morphology.

Responsibilities:

```txt
lemma
part-of-speech tags
readings
base forms
language-specific analyzers
disambiguation support
```

This is one of the hardest parts for full compatibility.

Update (2026-12-12): the OpenNLP chunker exists (`og-tagger/src/opennlp.rs`) and feeds chunk-aware pattern matching, alongside the per-language dictionary taggers.

## `og-languagemodel`

N-gram/language-model compatibility if you want parity with LT features using language models.

Do not add AI. This is for traditional statistical n-gram features only.

## `og-langs`

Language modules.

```txt
og-langs/
  en/
  de/
  fr/
  es/
  pt/
  pl/
  nl/
  ...
```

Each language module contains:

```txt
grammar.xml
style.xml
disambiguation.xml
spell dictionaries
tagger dictionaries
abbreviations
native Rust rule ports
tests
```

## `og-test-runner`

Rust equivalent of LT rule test runner.

LanguageTool docs say grammar rules can be tested via IDE/JUnit, command-line `testrules.sh`/`testrules.bat`, or Maven `mvn clean test`. ([GitHub][7]) Your Rust rewrite needs an equivalent runner.

## `og-compat`

Compatibility tooling:

```txt
Run Java LT and Rust OG on same input
Compare JSON responses
Compare matches
Compare offsets
Compare replacements
Compare rule IDs
Generate diff reports
```

## `og-bench`

The 12th crate: measurement harness for engine build, rule matching and dictionary lookups, with golden signatures under `crates/og-bench/golden/` (`clean.json`, `err.json`, `multi.json`). Manual Java-vs-Rust runs go through [benchmarks.yml](../.github/workflows/benchmarks.yml); see matrix section 6.

# 3. Migration strategy

Do not manually rewrite random files blindly.

Use a compatibility-driven migration.

```txt
Step 1:
Freeze one LanguageTool upstream commit.

Step 2:
Vendor/copy required resource files:
- grammar.xml
- style.xml
- disambiguation.xml
- dictionaries
- test files
- example sentences

Step 3:
Build Rust engine skeleton.

Step 4:
Make Rust /v2/check return LT-shaped JSON.

Step 5:
Port XML parser.

Step 6:
Port tokenizer/sentence splitter.

Step 7:
Port PatternRule engine.

Step 8:
Port spellcheck.

Step 9:
Port taggers/morphology.

Step 10:
Port Java Rule classes language by language.

Step 11:
Run same test suite until parity.
```

# 4. Test strategy

This is the most important part.

Your real metric is not “does it compile?” It is:

```txt
For the same input,
same language,
same enabled/disabled rules,
same mother tongue,
same picky mode/settings,

Rust output == Java output
```

## Test categories

```txt
1. XML validation tests
2. XML rule example tests
3. Pattern rule tests
4. Sentence tokenizer tests
5. Word tokenizer tests
6. POS tagger tests
7. Disambiguator tests
8. Spellchecker tests
9. Java-rule-port tests
10. Full /v2/check golden tests
11. Cross-language regression tests
12. Performance tests
```

LanguageTool build/test logs show language rule testing includes XML validation for `grammar.xml`, `style.xml`, remote rule filters, pattern rule tests, rule ID uniqueness, and loading thousands of rules for a language. One reported English run loaded 6117 rules. ([GitHub][8])

## Golden output tests

Create fixtures:

```txt
fixtures/
  en/
    input_001.txt
    expected_java.json
    expected_rust.json
  de/
  fr/
  es/
```

Generate expected output by running official Java LanguageTool at the frozen commit.

Then Rust must match.

Compare:

```txt
rule.id
message
shortMessage
offset
length
replacements
category
issueType
context
```

Offsets must be exact.

# 5. XML compatibility target

Because you want a pure rewrite, XML compatibility is not optional. It is central.

Your Rust XML engine must eventually support the LT rule language.

Start order:

```txt
Level 1:
basic <rule>, <pattern>, <token>, <message>, <suggestion>

Level 2:
regexp, case sensitivity, exceptions, antipatterns

Level 3:
rulegroups, examples, categories, default enable/disable

Level 4:
POS constraints, inflected forms, lemmas, skip/min/max

Level 5:
backreferences, markers, suggestion transforms

Level 6:
disambiguation rules

Level 7:
filter hooks / Java RuleFilter equivalents rewritten in Rust
```

Do not invent another rule format.

# 6. Native Java rule porting strategy

Every Java rule becomes one of:

```txt
1. Already expressible in XML → convert to XML if safe
2. Native Rust rule → direct port
3. Language-specific Rust rule → lives in og-langs/<lang>
4. Unsupported initially → tracked in compatibility matrix
```

Create a matrix:

```txt
Rule ID | Java class | Language | Rust status | Tests passing | Notes
```

Example statuses:

```txt
not_started
stubbed
ported
parity_pass
parity_fail
intentionally_skipped
```

# 7. Language migration order

Even if the goal is all languages, do not port all at once.

Use this order:

```txt
1. English
2. German
3. French
4. Spanish
5. Portuguese
6. Dutch
7. Polish
8. Ukrainian
9. Arabic/Urdu/etc.
```

Reason: English/German/French/Spanish will expose most engine features early: tokenization, XML rules, morphology, compound words, spelling, style rules, and complex rule classes.

# 8. Compatibility harness

The harness exists as the restored `og-compat` CLI (dev-only tooling in
`crates/og-compat`, never linked into `og-server`). It has four subcommands:

```bash
og-compat check    --rust-url URL --language en-US --input FILE | --text TEXT
og-compat compare  --rust-url URL (--java-url URL | --java-lt JAR [--java-port N]) --language L --input FILE | --text TEXT
og-compat fixtures --rust-url URL [--java-url URL | --java-lt JAR] [--fixtures-dir DIR=fixtures]
og-compat record   --rust-url URL [--fixtures-dir DIR=fixtures]
```

- `check` runs one input against the Rust server and prints its matches.
- `compare` runs the same input against Rust and Java LT and diffs them
  field by field: rule.id, message, offset, length, replacements and
  category (issueType is parsed from the Java side). It prints a PASS/FAIL
  report per match (missing match, offset mismatch, replacement mismatch,
  wrong category) and exits non-zero unless everything passes.
- `fixtures` replays every fixture file against its recorded golden.
- `record` (re)writes the Rust goldens from a live `og-server` (matches
  array only, so no volatile build-date churn), e.g.
  `og-compat record --rust-url http://127.0.0.1:8081`.

Fixture layout (`fixtures/en/` at the repo root):

```txt
fixtures/en/
  common_errors.txt
  common_errors.expected_rust.json
  whitespace.txt
  whitespace.expected_rust.json
```

The goldens are re-recorded on current HEAD (camelCase shape), not restored
stale from the fork. The in-process golden-fixtures test replays them and
self-skips when no LanguageTool resources are present; the broader in-code
golden suite in `og-compat` is unchanged.

Java side: `--java-url` talks to an already-running Java LT server;
`--java-lt JAR` spawns a local one
(`java -cp <jar> org.languagetool.server.HTTPServer --port <port>`) and
requires a local **Java 17+** runtime plus a LanguageTool jar. That spawn
is the documented dev-tooling carve-out (section 11): it happens only in
this dev CLI, never in `og-server`.

# 9. API server parity

Current endpoint surface (see [compatibility-matrix.md](compatibility-matrix.md)
section 4 for the full deviation ledger):

| Endpoint | Notes |
|---|---|
| `POST/GET /v2/check` | LT-shaped matches. `language=auto` is widened to all 35 engine-backed short codes (over the 29 fallback languages the detector loads today). `extendedSentenceRanges` is populated, with Java camelCase `detectedLanguages`. User words suppress spelling matches (see `/v2/words`). |
| `GET /v2/languages` | Engine-backed language list, derived from the 48 `ENGINE_CODES`. |
| `GET /v2/version` | Server version. |
| `GET /v2/info` | Software info (`OpenGrammar`). |
| `GET /v2/maxtextlength` | Advertised maximum text length (100,000). |
| `GET /v2/configinfo` | Java shape requiring `?language=` (missing/unknown is a 400). Software name `OpenGrammar`; lower-case `locQualityIssueType`; `minToCheckParagraph`, office flags and `ruleOptions` omitted; `isDictionaryBasedSpellingRule` wired across `SpellingCheckRule` and the native spellers. |
| `GET/POST/DELETE /v2/words`, `POST /v2/words/add`, `POST /v2/words/delete` | Anonymous in-memory per-process store (not persisted), default `limit=10`, batch mode supported (batch delete returns `any_removed`). Checker-level suppression is exact/case-insensitive and covers `SPELLING_RULE`, `MORFOLOGIK_RULE*`, `*_SPELLING_RULE`, `HUNSPELL*` and `*_SPELLER_RULE`; it runs after overlap filtering. |
| `GET /v2/users/me` | Anonymous non-premium stub; Java requires Basic Auth plus a user database. |

`/v2/check` params: `text`, `language`, `motherTongue`, `enabledRules`,
`disabledRules`, `enabledCategories`, `disabledCategories`, `level`,
`picky`. `motherTongue` is wired (it selects L2 false-friend loading).
`enabledOnly` is an **open question**: HEAD core semantics are restrictive
(`enabledRules` restricts to the listed set and there is no `enabledOnly`
parameter), while the fork emulated additive `enabledRules` semantics at
the API layer. Do not restore the two-pass behaviour blindly — adjudicate
with a real Java comparison via `og-compat compare` first.

Response shape: `software`, `warnings`, `language`, `matches`,
`sentenceRanges`, `extendedSentenceRanges` (populated, see above). On
`RuleMatchRule`, `sourceFile` is populated for XML rules and `isPremium`
is present internally with skip-if-false serialisation; `group`, `tags`,
`tempOff` and `confidence` are absent.

# 10. Hardest parts

The hard parts are not Axum or XML parsing.

The hard parts are:

```txt
exact offset compatibility
sentence splitting parity
tokenization parity
POS/morphology parity
disambiguation
spellchecker suggestion ranking
language-specific Java rules
compound-word languages like German
rules that depend on Java class behavior
test suite parity across 20+ languages
```

# 11. What to ignore permanently

For this rewrite:

```txt
No AI fallback
No LLM correction
No extension plan
No desktop
No LibreOffice
No Java server
No Java subprocess in og-server or shipped libraries at runtime
No JVM embedding
No TOML/YAML grammar format
No “simplified product MVP” as the final architecture
```

Dev-only exception: `og-compat compare --java-lt` may spawn a local Java
LanguageTool server (Java 17+) for comparison when run explicitly by a
developer; `og-server` and the shipped libraries never do.

# 12. Execution phases

## Phase 0 — Source audit — [DONE]

```txt
Freeze upstream LanguageTool commit.
List all Maven modules.
List compute-related modules.
List non-compute modules to ignore.
List all languages.
List all XML files.
List all Java Rule classes.
List all tests.
```

Deliverable:

```txt
COMPATIBILITY_MATRIX.md
LANGUAGE_MODULES.md
JAVA_RULE_PORT_LIST.md
TEST_PORT_LIST.md
```

**Status:** Done and maintained. The upstream revision is frozen (`LT_FROZEN_REF` in `release.yml`, see header), the living ledger is [compatibility-matrix.md](compatibility-matrix.md), and per-suite evidence is recorded under [attributions/](attributions/).

## Phase 1 — Rust API shell — [DONE]

```txt
Axum server
/v2/check
/v2/languages
LT-compatible response structs
No real checking yet
```

Deliverable:

```txt
curl /v2/check works and returns valid LT-shaped JSON.
```

**Status:** Done. The server in `og-api` serves the full route table in section 9 (`/v2/check` included, with LT-shaped software, language, matches, sentenceRanges and populated `extendedSentenceRanges`). `motherTongue` is wired through `CheckRequest` into engine L2 loading; `language.name`, `longCode` and `RuleMatch.type` are emitted.

## Phase 2 — Core text model — [DONE]

```txt
Document
Sentence
Token
AnalyzedSentence
AnalyzedTokenReadings
RuleMatch
offset model
```

Deliverable:

```txt
Can represent same data model as Java engine.
```

**Status:** Done. The core types and Checker pipeline run end to end for every engine. Current core evidence includes populated `extendedSentenceRanges` (`detectedLanguages`), `RuleMatchRule.sourceFile` for XML rules, skip-if-false `isPremium`, and `CheckRequest.user_words` suppression whose empty case is pinned byte-identical by test.

## Phase 3 — Tokenizer and sentence splitter — [DONE]

```txt
Port sentence splitting behavior.
Port tokenization behavior.
Preserve exact offsets.
Add tests.
```

Deliverable:

```txt
Tokenizer/sentence tests pass against Java fixtures.
```

**Status:** Done. SRX sentence splitting exists (`og-tokenizer/src/srx.rs`, fed by core resources — the `langpack-core` pack is required) alongside offset-preserving word tokenization with contraction handling. Additional language-specific splitter behaviour is tracked per language in the compatibility matrix, not by a single percentage.

## Phase 4 — XML parser/compiler — [DONE]

```txt
Parse grammar.xml.
Parse style.xml.
Parse examples.
Validate rule IDs.
Compile to Rule AST.
```

Deliverable:

```txt
Can load English grammar.xml without crashing.
```

**Status:** Done. The XML parser/compiler loads real `grammar.xml` plus `style.xml` and `grammar_custom.xml`, parses descriptions, sub-ids, urls, shorts and examples, and resolves entities through the shared `og-xml::RuleEntityResolver` promoted into `og-xml`. `<unify>` is parsed and executed by the runtime (section 5 below), not stubbed.

## Phase 5 — Pattern rule engine — [WORKING]

```txt
Implement token matcher.
Implement regex matching.
Implement exceptions.
Implement antipatterns.
Implement suggestions.
```

Deliverable:

```txt
Simple XML rule tests pass.
```

**Status:** Working, measured by pinned suites rather than a percentage. Token matching covers literal, regex, inflected, POS and chunk constraints, exceptions, antipatterns with immunisation, markers, backreferences, suggestion transforms and the `<unify>` runtime, with Java RuleFilter ports including the Catalan Wave 1 and Wave 2 filters. Current ceilings and residues per language are in matrix section 1.

## Phase 6 — Spellchecker — [WORKING]

```txt
Load dictionaries.
Detect unknown words.
Generate suggestions.
Rank suggestions.
Port spelling rule behavior.
```

Deliverable:

```txt
SPELLING_RULE parity for English basic fixtures.
```

**Status:** Working. Morfologik dictionary lookup and Hunspell `.dic`/`.aff` parsing both exist in `og-spell`, wired generically (`SpellingCheckRule`, `isDictionaryBasedSpellingRule` for configinfo) and through native spellers for de, ru-Yo, ast, br, da, eo, is, ml, nl and pl. Data-blocked spellers (lt, be, crh, ga-IE, el) are listed in matrix section 1 until their upstream dictionaries are present.

## Phase 7 — POS/morphology/tagging — [WORKING]

```txt
Load tagger dictionaries.
Produce lemma/POS readings.
Support disambiguation inputs.
```

Deliverable:

```txt
AnalyzedTokenReadings parity for selected fixtures.
```

**Status:** Working. Per-language dictionary taggers load upstream dictionaries and produce lemma/POS readings across the 35 engine short codes, and the OpenNLP chunker exists in `og-tagger` (`opennlp.rs`) feeding chunk-aware matching. Remaining per-language tagger gaps are tracked in the matrix, not here.

## Phase 8 — Disambiguation — [WORKING]

```txt
Port disambiguation XML.
Apply disambiguation before grammar rules.
Test POS-sensitive XML rules.
```

Deliverable:

```txt
POS-dependent pattern rules start passing.
```

**Status:** Working. The XML disambiguator loads and applies real `disambiguation.xml` files for the ported languages before grammar rules, including text/regex matching, POS constraints, groups, antipatterns and markers. The `<unify>` feature runtime is implemented (pattern-rule engine), so the former unify stub gap is closed.

## Phase 9 — Native rule ports — [WORKING]

```txt
Port Java Rule classes to Rust.
Port TextLevelRule classes.
Port RuleFilter-like hooks.
```

Deliverable:

```txt
Native rule parity per language.
```

**Status:** Working. Generic native and text-level rules live in `og-rules` and per-language native ports live in `og-langs`, measured by the pinned example suites and attribution notes per language (matrix section 1). Remaining unported classes are tracked there as residues instead of a single completion percentage.

## Phase 10 — Language modules — [WORKING]

Repeat per language:

```txt
load resources
run XML validation
run pattern tests
run spelling tests
run full check golden tests
port missing native rules
```

Deliverable:

```txt
Language marked parity_pass in compatibility matrix.
```

**Status:** Working across 48 `ENGINE_CODES`, 35 short codes and 45 canonical engines, with `style.xml`, `grammar_custom.xml`, disambiguation, taggers and spelling loaded per language where upstream provides them. Measured pinned-suite ceilings are tracked in matrix section 1 (en and de at ceiling; pt, ca, fr and zh pinned totals as listed there; sv/sl/el/ga zero residue).

## Phase 11 — Full test suite parity — [WORKING]

```txt
Port JUnit tests to Rust integration tests.
Run Java and Rust golden comparison.
CI enforces parity.
```

Deliverable:

```txt
cargo test passes.
og-compat reports acceptable parity.
```

**Status:** Working. `og-test-runner` runs XML example suites, pinned per-language example suites record current ceilings in the matrix, `og-compat` provides the restored `check`/`compare`/`fixtures`/`record` CLI with `fixtures/en/` goldens (section 8), `og-bench/golden/` holds golden signatures, and the CI test workflow [ci.yml](../.github/workflows/ci.yml) runs fmt, clippy and workspace tests alongside benchmarks, release and resources. Known caveat: `og-test-runner` resolves resources only via a hardcoded `/home/agent/...` path, so its real-grammar tests silently skip on CI and other hosts (see matrix section 5).

## Phase 12 — Performance — [WORKING]

Only after correctness.

```txt
Rule indexing
compiled regex cache
parallel sentence checking
dictionary memory optimization
zero-copy token spans where possible
```

Deliverable:

```txt
Rust equal or faster than Java on same fixtures.
```

**Status:** Working and ongoing. Evidence artefacts are the `og-bench` harness with its golden signatures, the manual Java-vs-Rust [benchmarks.yml](../.github/workflows/benchmarks.yml) workflow, and the perf campaign PRs #14-17 (shared engines, regex caches, rule indexing and suggestion-search bounds). No benchmark numbers are copied into this plan; run `og-bench` at the frozen revision for current figures (matrix section 6).

### Post-plan additions

Work after the original plan was written, recorded here so the phases above
stay readable as a plan of record:

- **Performance campaigns (PRs #14-17):** shared-engine pinning, regex and
  dictionary caching, first-token indexing and suggestion bounds, each
  landed with measured before/after evidence.
- **`og-bench` crate:** the permanent measurement harness, with golden
  signatures in `crates/og-bench/golden/` and manual runs via
  `benchmarks.yml`.
- **Release resource packs:** `resources.yml` publishes `langpack-core` (always
  required) plus per-language packs and `langpack-all`, cut from the frozen
  `LT_FROZEN_REF`; published langpacks currently ship no n-gram data.
- **Pinned per-language example suites:** successive refresh rounds pin
  evaluated/passed totals in code, with run notes under
  [attributions/](attributions/) and current ceilings consolidated in
  [compatibility-matrix.md](compatibility-matrix.md) section 1.
- **CI test workflow:** [ci.yml](../.github/workflows/ci.yml) runs fmt,
  clippy and workspace tests with LanguageTool resources fetched at the
  frozen ref, alongside the pre-existing benchmarks, release and resources
  workflows.

# 13. Final project definition

This is not a new Grammarly clone plan.

This is:

```txt
A Rust-native reimplementation of LanguageTool’s API-facing compute engine,
with LanguageTool XML/resource/test compatibility,
excluding desktop, LibreOffice, Java runtime, and non-compute integrations.
```

Correct success criteria:

```txt
1. Same /v2/check API shape.
2. Same rule IDs where resources are ported.
3. Same offsets.
4. Same suggestions where deterministic.
5. Same test suite behavior.
6. Same multilingual resource model.
7. No Java dependency at runtime.
```

[1]: https://dev.languagetool.org/public-http-api.html?utm_source=chatgpt.com "Public HTTP Proofreading API - dev.languagetool.org"
[2]: https://dev.languagetool.org/development-overview.html?utm_source=chatgpt.com "Development Overview | dev.languagetool.org"
[3]: https://github.com/languagetool-org/languagetool?utm_source=chatgpt.com "languagetool-org/languagetool: Style and Grammar ..."
[4]: https://github.com/languagetool-org/languagetool/blob/master/languagetool-core/src/main/java/org/languagetool/JLanguageTool.java?utm_source=chatgpt.com "JLanguageTool.java"
[5]: https://dev.languagetool.org/tips-and-tricks.html?utm_source=chatgpt.com "Tips and Tricks | dev.languagetool.org"
[6]: https://www.danielnaber.de/publications/fosdem2014.pdf?utm_source=chatgpt.com "How we found a million style and grammar errors in the ..."
[7]: https://github.com/languagetool-org/languagetool-org.github.io/blob/master/tips-and-tricks.md?utm_source=chatgpt.com "languagetool-org.github.io/tips-and-tricks.md at master ..."
[8]: https://github.com/languagetool-org/languagetool/issues/10327?utm_source=chatgpt.com "[en] Maven broken build, LanguageTool-20240216- ..."
