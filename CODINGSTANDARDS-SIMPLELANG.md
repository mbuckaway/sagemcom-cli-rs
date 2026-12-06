# Simple Language Standards

**One meaning per word, one idea per sentence — text a tired reader parses on the first pass.**

This document is a **language-neutral** standard for the human-language text produced while
coding: comments and docstrings, error/log/CLI messages, markdown documentation, and
commit/MR text. Read it before you write or edit any of these, in every language, alongside
the language-specific standard. Three boundaries apply. Identifier and API naming is out of
scope — each language standard owns naming. `CODINGSTANDARDS-UX.md` Rule 5 owns the content
and tone of end-user-visible copy — this standard defers to it there.
`CODINGSTANDARDS-SIMPLECODE.md` Rule 12 decides *whether* a comment exists — this standard
governs only *how* it is worded. The rules bind text you add or change, not untouched
existing text. The normative prose of this document follows its own rules.

It exists because comments, docstrings, and messages are read most often by future
maintainers and by AI coding agents, and both mis-read ambiguous wording. The rules are
adapted from ASD-STE100 Simplified Technical English, Issue 9 — a controlled language used
since the 1980s in safety-critical maintenance documentation. No published study measures
controlled language applied to code text, so these rules argue from mechanism, not from
measured code-specific benefit. Text that reads plausibly is not text that is verified
clear. Wording findings are fixed in flight while writing, or raised as review comments —
never a reason to stop work.

## Core Philosophy

> "Readability counts." — The Zen of Python (PEP 20)

> "Never use a long word where a short one will do." — George Orwell, *Politics and the
> English Language* (1946)

> One word, one meaning, one part of speech — the core principle of the ASD-STE100
> dictionary (paraphrased from asd-ste100.org, "About STE").

**The contract:**

- **One word, one meaning.** In a given codebase, a term names exactly one thing, and one
  thing has exactly one name.
- **Extends, never overrides.** SIMPLECODE owns whether text exists. UX owns end-user copy.
  Language standards own naming and docstring structure. This standard owns only the wording.
- **Advisory by severity.** Fix wording in flight while writing. Raise it as a review comment
  when reviewing. Never stop work for wording — that escalation stays with the code standards.

---

## The Rules

### 1. Use one plain word — the simplest word that says it, the same way everywhere

- **ALWAYS** choose the short common word over the ornate one — "use," not "utilize"
  (see the Vocabulary table).
  Why: rare words raise reading cost for every future reader and add no precision. [STE 1.1, 1.3]
- **ALWAYS** give a word the same one meaning everywhere in the repo.
  Why: a reader who saw "flush" mean one thing assumes that meaning at the next use. [STE 1.3, 9.2]
- **NEVER** use slang, idiom, humor, or regional phrasing in governed text.
  Why: idioms do not travel — across readers, teams, or models — and they age badly. [STE 1.10]

```
# Wrong — ornate and vague
# Utilize the aforementioned mechanism to facilitate retry orchestration.

# Correct — plain and exact
# Use the retry queue in send_with_retry() to resend failed uploads.
```

### 2. Keep precise domain terms — plain language never overrides precision

- **ALWAYS** keep an established term of art — "idempotent," "mutex" — when it is the
  precise name.
  Why: the precise term carries one exact meaning — replacing it loses information. [STE 1.5, 1.6, 1.8]
- **ALWAYS** use one name per concept — introduce a long official term in full once, then
  its short form.
  Why: synonym drift ("config" here, "settings" there) makes one thing read as two. [STE 1.9, 1.11, 2.2]
- **NEVER** merge terms that name different things (see Approved distinctions).
  Why: "verify" and "validate" name different checks — collapsing them hides which one runs. [STE 1.11]
- **NEVER** stack more than three nouns or modifiers — break the pileup with prepositions.
  Why: "retry queue overflow handler policy" makes the reader guess what modifies what. [STE 2.1 ‡]

### 3. Use the dual-role registry — software words work as noun and verb

STE forbids using a noun as a verb. Software English legitimately does both — "the commit"
and "commit the change." This rule is the standard's largest declared deviation.

- **ALWAYS** let grammar disambiguate a dual-role word: an article marks the noun, an object
  marks the verb.
  Why: "cache the result" and "the cache is stale" are each unambiguous on their own. [replaces STE 1.2, 1.7, 1.13]
- **NEVER** verb a word outside the registry — "action this item," "solution the problem."
  Why: nonce verbs make the reader stop and re-parse. [replaces STE 1.7]

### 4. Use simple tenses — present, simple past, simple future

- **ALWAYS** describe behavior in the simple present: "The daemon retries three times, then
  raises."
  Why: simple tenses parse on the first pass — stacked verb chains are where meaning hides. [STE 3.2]
- **NEVER** use perfect or progressive forms ("has been retried," "is being processed")
  when a simple tense says it.
  Why: complex verb chains bury who did what, and when. [STE 3.2, 3.4]
- **NEVER** hedge with stacked auxiliaries — "might possibly need to be updated."
  Why: either it needs updating (say so) or it does not (delete the sentence). [STE 3.4]
- A past participle works as a condition-adjective ("the cached value"). An "-ing" word is
  fine inside an established term ("logging config") or a heading, but not where the actor
  becomes ambiguous. RFC 2119 keywords and the house **ALWAYS**/**NEVER** voice are exempt —
  STE has no modal-verb ban, whatever some summaries claim. [STE 3.3, 3.5]

### 5. Prefer the active voice — name the actor

- **ALWAYS** name the actor: "The daemon writes the log," not "the log is written."
  Why: passive hides who acts, so the reader must guess the agent. [STE 3.6]
- Passive is allowed when the agent is unknown or irrelevant, when the runtime or framework
  is the agent, and for error conditions ("access is denied").
  Why: STE 3.6 itself permits unknown-agent passive — "STE bans passive" is a misreading. [STE 3.6]
- **NEVER** use passive to blur responsibility in commit or MR text ("a bug was introduced").
  Why: the reviewer needs to know which change did it. [STE 3.6]

### 6. Use a verb for the action — not a noun wrapper or a catch-all

- **ALWAYS** write the action as a verb: "validate the input," not "perform validation of
  the input."
  Why: the nominalized form is longer and hides the actor-action-object shape. [STE 3.7]
- **NEVER** use a catch-all verb — handle, process, manage — where a specific verb exists.
  Why: "handles errors" says nothing — "retries three times, then raises" says everything. [STE 3.7]
- Prefer a single verb over a phrasal verb when both fit, but established software phrasal
  verbs stay: log in, set up, roll back, opt in, shut down.
  Why: the established phrase is the term the reader knows. [STE 9.3]

### 7. Keep sentences short — 20 words procedural, 25 descriptive

Two registers set the caps. Procedural text tells the reader to do something: README setup
steps, runbooks, CLI help, error-message remediation, commit subjects. Descriptive text
explains state or behavior: comments, docstring bodies, log messages, MR descriptions.

- **ALWAYS** keep procedural sentences to 20 words and descriptive sentences to 25, counted
  per Rule 13.
  Why: past these lengths, readers and models start dropping clauses. [STE 4.1, 5.1, 6.3 †]
- **NEVER** chain more than two clauses with and/or/but — split into sentences.
  Why: each added clause multiplies the ways a sentence can be parsed. [STE 4.1]

### 8. Do not drop words — telegraphic text saves keystrokes and costs meaning

- **ALWAYS** keep subjects, verbs, and articles: "The lock is held," not "Lock held."
  Why: dropped words force the reader to reconstruct the grammar, and reconstructions differ. [STE 4.2, 4.5]
- **ALWAYS** write "that" after verbs like check, make sure, means, and so: "Check that the
  port is free."
  Why: without "that," the reader first parses the noun as a direct object. [STE GR-1 — topic]
- Exempt: commit subjects, mandated templates (SHELL `Globals:`/`Returns:` blocks,
  `TODO(username):`), labels, and table cells. Contractions are permitted — a stated
  deviation from STE 4.2.

### 9. Instruct one step at a time — imperative, condition first

- **ALWAYS** write one instruction per sentence or step, in the imperative: "Run the gate.
  Fix what fails."
  Why: merged steps get half-done — the imperative removes "who does this, me or the system?" [STE 5.2, 5.3]
- **ALWAYS** put the condition before the command, separated by a comma: "If the build is
  red, do not deploy."
  Why: a trailing condition arrives after the reader has started the action. [STE 5.4]
- **ALWAYS** write docstring and doc-comment summaries in the imperative, in every language:
  "Return the label," not "Returns the label."
  Why: PEP 257 mandates it for Python, and one workspace voice beats two. Documented
  deviation: Oracle's Javadoc guide prefers third-person. [STE 5.3]
- **NEVER** hide an instruction inside a Note — notes give information only.
  Why: readers skip notes while executing steps. [STE 5.5]

```
# Wrong — nominalized error, no next step   |   # Wrong — past tense, vague commit
Connection failure occurred during the      |   Fixed some issues with retries that
synchronization process.                    |   were happening sometimes

# Correct — cause, then imperative remediation
Cannot reach GitLab at gitlab.example.com: connection timed out.
Check that the VPN is up, then run: claudebot status

# Correct — imperative and exact (house subject form)
Update claudebot: retry failed uploads three times before raising
```

### 10. Break complex text into lists — connect what stays prose

- **ALWAYS** use a vertical list for three or more parallel items, or for nested conditions.
  Why: a list makes the structure visible — prose makes the reader build it in their head. [STE 4.3]
- **ALWAYS** connect related sentences with explicit connectors — then, because, so, as a
  result.
  Why: an unmarked topic change reads as a contradiction or a non sequitur. [STE 4.4]

### 11. Build documentation paragraphs — point first, one topic, six sentences

Scope: markdown docs and MR descriptions — not inline comments.

- **ALWAYS** put the point in the first sentence, then add detail gradually.
  Why: readers scan docs, and the first sentence is often all they read. [STE 6.1, 6.2 †]
- **ALWAYS** keep one topic per paragraph, and at most six sentences.
  Why: a paragraph is a promise of one topic — break it and the reader loses the thread. [STE 6.4, 6.5, 6.6 †]
- **NEVER** rotate synonyms for an established key term to "improve style."
  Why: repetition of the key term is what lets the reader track it. [STE 6.2 †]

### 12. Warn before destructive operations — risk word first, then consequence

- **ALWAYS** open with a risk word matched to severity: WARNING for irreversible loss (data,
  firmware, prod), CAUTION for recoverable damage.
  Why: the risk word is the trigger a scanning reader reacts to. [STE 7.1]
- **ALWAYS** lead with the command or condition, then state the concrete consequence.
  Why: a warning without a consequence reads as decoration and gets ignored. [STE 7.2, 7.3]
- **NEVER** hedge a destructive warning or bury it in a paragraph.
  Why: "you may want to be careful here" stops nobody. [STE 7.2]

```
# Wrong — hedged and buried
Note: it might be a good idea to double-check things before flashing.

# Correct — risk word, command, consequence
WARNING: flashbench --force erases the bench firmware. Confirm that the
bench is reserved to you before you run it.
```

### 13. Punctuate simply — and count a backticked token as one word

The counting rule for Rule 7's caps: a backticked identifier, path, URL, flag, version, or
format placeholder counts as one word. Parenthetical text counts as one word. A hyphenated
compound counts as one word. A list lead-in colon ends the sentence. [STE 8.4, 8.5, 8.6, 8.7]

- **ALWAYS** write two sentences where prose would need a semicolon (code syntax is code).
  Why: the semicolon exists to make long sentences longer. [STE 8.1]
- **ALWAYS** hyphenate compound modifiers: "diff-scoped review," "three-word cap."
  Why: the hyphen shows which words bind together. [STE 8.2]
- **NEVER** put a load-bearing instruction in parentheses — short asides only.
  Why: readers treat parentheses as skippable. [STE 8.3]

### 14. Make every reference unambiguous — one referent per pronoun

- **ALWAYS** give every "it," "they," and "this" exactly one plausible referent — otherwise
  repeat the noun.
  Why: an ambiguous pronoun is a coin flip you hand to every reader. [STE GR-3 — topic]
- **NEVER** use bare "this" as a subject — write "this flag," "this retry loop."
  Why: bare "this" points at the whole previous paragraph at once. [STE GR-4 — topic]
- **NEVER** use Latin abbreviations in normative text — write "for example" and "that is,"
  and finish lists instead of writing "etc."
  Why: they are misread and mis-expanded — Kubernetes and GitLab ban them too. [STE GR-6 — topic]

### 15. Stay consistent — and rewrite rather than patch

- **ALWAYS** keep one terminology and one style per repo, and match the surrounding document
  when editing.
  Why: a style seam signals a meaning seam where none exists. [STE 9.4]
- **ALWAYS** rewrite the sentence when a word swap breaks it — never thesaurus-patch.
  Why: a patched sentence keeps the old structure with the new word wedged in. [STE 9.1]

---

## Quick decision heuristics

Before you commit the text, ask:

- **"Will a tired reader parse this on the first pass?"** No → split and simplify (Rules 1, 7).
- **"Does each term mean exactly one thing here?"** No → pick one name (Rules 2, 3, 15).
- **"Is the action a verb with a named actor?"** No → rewrite active and specific (Rules 5, 6).
- **"Does the instruction lead with its condition, one step per sentence?"** No → invert and
  split (Rules 8, 9).
- **"Is the reader an end user?"** Yes → `CODINGSTANDARDS-UX.md` Rule 5 owns the copy — defer.
- **"Is this text exempt?"** Check the When NOT list before rewording (templates, quoted
  errors, asserted strings).

---

## Review checklist

Apply to text **added or changed in this diff** only. In review runs, the checklist binds on
code-file diffs and README.md. Other markdown is governed when written, not re-reviewed (per
the AGENTS.md review rules).

- [ ] Plain common words — no Avoid-table word in new text. (Rule 1)
- [ ] Domain terms kept, no synonym drift, approved distinctions intact. (Rule 2)
- [ ] No verbed word outside the dual-role registry. (Rule 3)
- [ ] Simple tenses — no stacked auxiliaries or hedges. (Rule 4)
- [ ] Active voice with a named actor, or an allowed passive. (Rule 5)
- [ ] Specific verbs — no bare handle/process/manage. (Rule 6)
- [ ] Procedural ≤ 20 words, descriptive ≤ 25 (backticked tokens count as one). (Rule 7)
- [ ] No dropped subjects, verbs, or articles outside the exempt forms. (Rule 8)
- [ ] One instruction per sentence, imperative, condition first. (Rule 9)
- [ ] Lists used for ≥ 3 parallel items — connectors present in prose. (Rule 10)
- [ ] Doc paragraphs: point first, one topic, ≤ 6 sentences. (Rule 11)
- [ ] Destructive operations carry a risk word and a consequence. (Rule 12)
- [ ] No semicolons in prose — no load-bearing parentheses. (Rule 13)
- [ ] Every pronoun has one referent, no bare "this," no Latin abbreviations. (Rule 14)
- [ ] Terminology and style match the surrounding text. (Rule 15)

---

## When NOT to apply these rules

Do **not** apply these rules to:

- Verbatim upstream or vendor error text, and quoted API or tool output.
- Strings asserted by tests or parsed by dashboards and alert queries — rewording breaks them.
- Regex, format, protocol, and SQL strings, and other machine-consumed text.
- i18n resource files (`.strings`, `strings.xml`, `.po`) — translation pipelines own them.
- Generated code and generated docs, and vendored third-party code.
- Legal and license text.
- Mandated templates: SHELL's `Globals:`/`Arguments:`/`Returns:` blocks, the
  `TODO(username):` form, and the commit skill's `Update <project>: ...` subject form.
- Precise domain terms of art — Rule 2 protects them from Rule 1.

Mark a deliberate in-line deviation with `# wording-exempt: <reason>` so review does not
re-flag it.

The test for every sentence is the same: **does each word carry exactly one meaning the
reader already knows?** Keep the words that do. Replace the words that don't.

---

## Vocabulary

### Word substitutions

This table is this standard's own curated list, built from public plain-language references
and a scan of this workspace's real text. It is not an excerpt of the ASD-STE100 dictionary.
Workspace scan (August 2026): ensure 926 hits, simply 515, utilization 511, additionally
362, functionality 327, perform 268. Replace on touch — diff-scoped, no mass rewrites. A
word that is part of an API or identifier name stays as written.

| Avoid | Use |
|---|---|
| utilize, utilise, utilization, make use of, leverage (as a verb) | use |
| functionality | feature, behavior |
| in order to / prior to | to / before |
| subsequently, subsequent to | then, after |
| commence, initiate / terminate | start / stop, end |
| accomplish, achieve | do, complete |
| obtain, acquire | get |
| perform | do — or the specific verb (validate, copy, send) |
| ensure | make sure that, check that |
| facilitate / assist | help, enable / help |
| demonstrate | show |
| sufficient / numerous | enough / many |
| approximately | about |
| additionally, furthermore, moreover | also |
| thus, hence, consequently, accordingly | so, as a result |
| whilst | while |
| regarding, concerning | about, for |
| modification, alteration | change |
| attempt, endeavor (as verbs) | try |
| erroneous / optimal | wrong, incorrect / best |
| permit (as a verb) | allow, let |
| is able to, has the ability to | can |
| in the event that / due to the fact that / at this point in time | if / because / now |
| a number of / with the exception of | some, several / except |
| comprehensive | complete, full |
| robust, seamless | state the actual property (retries, validated input, no restart) |
| simply, basically, essentially, actually (as filler) | delete the word |
| it should be noted that, note that (as filler) | delete the phrase |
| aforementioned | repeat the name |

### Approved distinctions

Term pairs this standard refuses to merge — each side names a different thing:

- **verify / validate** — confirm a fact is true / check input against rules.
- **parameter / argument** — the name in the signature / the value passed in.
- **error / failure / fault** — the bad state / the observable wrong behavior / the defect.
- **authentication / authorization** — who you are / what you may do.
- **concurrent / parallel / async** — overlapping in time / simultaneous on cores /
  non-blocking control flow.
- **mock / stub / fake / spy** — distinct test doubles, never interchangeable. Create
  every double with the standard mocking library, never a hand-rolled fake.

  Allowed test techniques, all inside the four categories: Arrange-Act-Assert (AAA),
  equivalence partitioning, boundary value analysis, negative-path, decision tables,
  parameterized/table-driven, test doubles at I/O boundaries, mock-argument
  verification, golden-file/snapshot, state-transition. Property-based, BDD, security,
  regression, and A/B are permitted techniques, never categories.
- **unit / functional / integration / smoke** — the four authorized test categories,
  never collapsed into "tests."

### Dual-role words

Approved as both noun and verb: build, cache, commit, diff, filter, hash, index, log, map,
merge, mock, parse, patch, push, request. Projects may extend the registry in their own
docs. Grammar must disambiguate every use (Rule 3).

---

## Appendix: ASD-STE100 Issue 9 traceability

The table maps ASD-STE100 **Issue 9 (January 15, 2025)** — 53 writing rules in 9 sections,
plus general recommendations GR-1..GR-8 — to this standard. Rule numbers are issue-specific:
Issue 8's rule 2.3 is Issue 9's 4.5. Re-verify the mapping at Issue 10 (January 2028).

† Section 6 numbering and wording are corroborated by multiple independent sources but are
not confirmed against the official PDF, which does not permit text extraction.
‡ Sources differ on STE 2.1 — "three nouns" versus "three words." The stricter "words"
reading is chosen deliberately.

| STE (Issue 9) | Disposition | Home | One-line reason |
|---|---|---|---|
| 1.1, 1.3 | Adapted | R1 | plain common English plus established domain terms, one meaning each |
| 1.2, 1.7, 1.13 | Relaxed (replaced) | R3 + Vocabulary | dual-role registry replaces the part-of-speech ban |
| 1.4 | Dropped | — | dictionary-bound word forms — no dictionary is shipped |
| 1.5, 1.12 | Adapted | R2 | a term is legitimate when established in the project, ecosystem, or field |
| 1.6, 1.9 | Adapted | R2 | unusual words only as genuine terms of art — prefer the short clear term |
| 1.8, 1.11 | Adapted | R2 | use the established term — one name per concept |
| 1.10 | Adapted | R1 | no slang, idiom, humor, or regional phrasing |
| 1.14 | Dropped | — | spelling follows the surrounding project |
| 2.1 | Relaxed | R2 | ≤ 3 stacked nouns/modifiers ‡ — official terms exempt |
| 2.2 | Adapted | R2 | introduce a long official term in full once, then the short form |
| 3.1 | Dropped | — | dictionary-bound verb forms |
| 3.2, 3.3 | Adapted | R4 | simple tenses — past participle as condition-adjective stays legal |
| 3.4 | Relaxed | R4 | no stacked auxiliaries — RFC 2119 and house ALWAYS/NEVER voice exempt |
| 3.5 | Relaxed | R4 | only ambiguous verbal "-ing" restricted — gerund terms exempt |
| 3.6 | Relaxed | R5 | named actor — passive widened to runtime-as-agent and error conditions |
| 3.7 | Adapted | R6 | a direct verb, not a nominalized action |
| 4.1 | Adapted | R7 | short clear sentences — caps live with 5.1/6.3 |
| 4.2 | Relaxed | R8 | keep subjects/verbs/articles — exempt fragments, contractions permitted |
| 4.5 | Adapted | R8 | keep articles and demonstrative adjectives before nouns |
| 4.3, 4.4 | Adapted | R10 | vertical lists for parallel items — explicit connectors in prose |
| 5.1, 6.3 † | Adapted | R7 | ≤ 20 procedural / ≤ 25 descriptive words, counted per R13 |
| 5.2, 5.3 | Adapted | R9 | one instruction per sentence, imperative — extended to doc comments |
| 5.4 | Adapted | R9 | condition before command, separated by a comma |
| 5.5 | Adapted | R9 | notes give information only, never instructions |
| 6.1, 6.2, 6.4, 6.5 † | Adapted | R11 | point first, key-term repetition, one topic per paragraph |
| 6.6 † | Relaxed | R11 | ≤ 6 sentences per paragraph — docs and MR descriptions only |
| 7.1–7.3 | Adapted | R12 | risk word matched to severity, then the consequence |
| 8.1, 8.2, 8.7 | Adapted | R13 | no semicolons in prose — hyphenated compounds count as one word |
| 8.3 | Relaxed | R13 | short asides only — no load-bearing instruction in parentheses |
| 8.4–8.6 | Adapted | R13 | counting rules, extended: a backticked token counts as one word |
| 9.1, 9.4 | Adapted | R15 | rewrite instead of thesaurus-patching — one style per repo |
| 9.2 | Adapted (folded) | R1 | duplicates 1.2/1.3 (TechScribe's own note) — folded |
| 9.3 | Relaxed | R6 | prefer single verbs — established software phrasal verbs exempt |
| GR-1 | Adapted (topic) | R8 | "that" after check/make sure/means/so — per Google and Microsoft |
| GR-3, GR-4 | Adapted (topic) | R14 | unambiguous referents, no bare "this" — per GitLab |
| GR-6 | Adapted (topic) | R14 | "for example"/"that is" over Latin abbreviations — per Kubernetes |
| GR-2, GR-5, GR-7, GR-8 | Dropped | — | content unverified without the official PDF — revisit at Issue 10 |

Coverage: 53/53 rules dispositioned — 39 adapted, 11 relaxed (1.2, 1.7, 1.13, 2.1, 3.4,
3.5, 3.6, 4.2, 6.6, 8.3, 9.3), 3 dropped (1.4, 1.14, 3.1). GR: 4 adapted as topics, 4
dropped. GR rows adapt the topic only — the official GR text was not available.

---

## Sources

This standard is grounded in the following references (26 cited below — over 100 reviewed
during research).

**ASD-STE100 official (STEMG / ASD)**

- ASD-STE100 Downloads (request a free official copy) — STEMG — https://www.asd-ste100.org/STE_downloads.html
- Official Issue 9 request form — STEMG — https://forms.gle/7gqWUtj2UK2CBTBv5
- About STE — STEMG — https://www.asd-ste100.org/about_STE.html
- STE FAQ — STEMG — https://www.asd-ste100.org/STE_faq.html
- STEMG home (Issue 9 release date, copyright and trademark notice) — https://www.asd-ste100.org/
- STE and software tools (no-endorsement notice) — STEMG — https://www.asd-ste100.org/STEsoftware.html

**Independent STE rule documentation**

- Issue 9 rules covered by the term checker — TechScribe — https://www.simplified-english.co.uk/rules-ste9.html
- Term checker customization (technical verbs 1.12.1–1.12.4) — TechScribe — https://www.simplified-english.co.uk/customization.html
- STE rule history across issues (pre-Issue-9 numbering) — markup.ai — https://support.markup.ai/hc/en-us/articles/10210995127698-STE-Simplified-Technical-English
- ASD-STE100 Issue 9: setting a standard — tcworld — https://www.tcworld.info/e-magazine/technical-writing/asd-ste100-issue-9-setting-a-standard-for-technical-documentation
- Zambrini & Chiarello (STEMG members), MDTT 2023 — CEUR Vol-3427 — https://ceur-ws.org/Vol-3427/short2.pdf
- Simplified Technical English (history and adoption — not reliable for rule numbers) — Wikipedia — https://en.wikipedia.org/wiki/Simplified_Technical_English

**Developer style guides that independently converge**

- Write for a global audience — Google developer documentation style guide — https://developers.google.com/style/translation
- Procedures (one action per step, location before action) — Google — https://developers.google.com/style/procedures
- Writing tips for global communications — Microsoft Style Guide — https://learn.microsoft.com/en-us/style-guide/global-communications/writing-tips
- Error message guidelines — Microsoft Win32 — https://learn.microsoft.com/en-us/windows/win32/debug/error-message-guidelines
- Documentation style guide — Kubernetes — https://kubernetes.io/docs/contribute/style/style-guide/
- Documentation style guide — GitLab — https://docs.gitlab.com/development/documentation/styleguide/
- PEP 257 – Docstring Conventions — https://peps.python.org/pep-0257/
- Javadoc tool guide (third-person style — deviation recorded in Rule 9) — Oracle — https://www.oracle.com/technical-resources/articles/java/javadoc-tool.html
- RFC 2119 – normative keywords — https://www.rfc-editor.org/rfc/rfc2119.txt

**Prior art and criticism**

- Verifiable Source Code Documentation in Controlled Natural Language — Kuhn & Bergel — https://arxiv.org/abs/1311.2702
- Simplified English for software documentation (workshop) — Write the Docs AU 2023 — https://www.writethedocs.org/conf/australia/2023/workshop-ste/

**Plain language and enforcement substrate**

- Politics and the English Language — George Orwell (1946) — https://www.orwellfoundation.com/the-orwell-foundation/orwell/essays-and-other-works/politics-and-the-english-language/
- PEP 20 – The Zen of Python — https://peps.python.org/pep-0020/
- Vale prose linter (a possible future enforcement substrate) — https://vale.sh/

**Related standards** — `CODINGSTANDARDS-SIMPLECODE.md` (whether text exists — simplicity
discipline) and `CODINGSTANDARDS-UX.md` (end-user copy content and tone). Apply both in
addition to this document.

---

**Document Status:** Active
**Last Updated:** August 4, 2026
**Applies To:** All comments, docstrings, error/log messages, markdown documentation, and commit/MR text, all languages (read alongside the language-specific standard — defers to CODINGSTANDARDS-UX.md for end-user-visible copy)
**Authority:** Adapted from ASD-STE100 Issue 9 (January 15, 2025) — not endorsed or certified by ASD or the STEMG — plus the plain-language and developer-style sources above. Re-verify the rule mapping at Issue 10 (January 2028).
