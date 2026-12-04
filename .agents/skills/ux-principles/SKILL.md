---
name: ux-principles
description: Reference for reasoning about design decisions and trade-offs. Use when asked "why do users do X", "should this be a wizard or one page", "what's an affordance/signifier/mental model", "how do I reduce cognitive load", "explain this UX concept", or when weighing design alternatives before anything is built.
---

# UX Principles

Foundational theory — mental models, affordances, human memory and attention — for reasoning about design decisions and explaining *why* an approach will or won't work. Use before or during design discussions; for auditing a finished UI use `ux-review`, for concrete build values use `ui-craft`.

## Reference files

- `references/mental_models_conceptual_design.md` — conceptual models, consistency, mapping, how users form (often wrong) theories of a system
- `references/affordances_signifiers_discoverability.md` — affordances vs signifiers, constraints, making possible actions perceivable
- `references/cognitive_load_memory_attention.md` — working-memory limits, recognition vs recall, attention, reading behavior, word count

Each file opens with a **Glossary** — the primary asset of this skill. Entries give term, definition, and related terms; use them to define concepts precisely (e.g. affordance vs signifier, slip vs mistake, knowledge in the world vs in the head). Principles and Facts → Rules sections follow. **Bold** = high-confidence (multi-source). CONFLICT items carry two defensible expert positions.

## Workflow

1. For "what is X" questions: answer from the glossary entry, keeping the source's precise distinction (many of these terms are commonly conflated). Follow related-term links for adjacent concepts.
2. For "should we do X or Y" questions: find the principles bearing on each option, lay out the trade-off in the knowledge base's own terms, and recommend — citing source ids.
3. When two sources conflict (e.g. consistency vs clarity, broad-shallow vs deep hierarchies), present both positions from the CONFLICT note and state which conditions favor each. Don't silently pick a side.
4. When explaining a prediction about user behavior, anchor it in a FACT (the empirical claim), then apply the paired RULE.

## Rules

- Claims about how humans perceive, remember, or decide come from the reference files, cited by source id. General knowledge may frame the answer but not substitute for it.
- Keep FACT → RULE pairing intact when quoting: the fact is the evidence, the rule is the design consequence.
- These are principles, not laws — the knowledge base itself notes trade-offs (e.g. knowledge in the world vs head). Present them as reasoned defaults.
