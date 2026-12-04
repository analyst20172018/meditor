---
name: ux-review
description: Heuristic UX evaluation of existing UI. Use when asked to "review this UI", "critique this screen/page/flow", "find usability problems", "audit this design", "why is this form confusing", or when given a screenshot, mockup, HTML, or written description of an interface to assess.
---

# UX Review

Evaluate existing interfaces against a curated knowledge base (Krug, Norman, Johnson, Practical UI). Findings must cite a principle from the reference files — never invent heuristics.

## Reference files

Read the ones relevant to what's under review; for a full audit, read all four:

- `references/scannability_visual_hierarchy.md` — how users actually read pages, hierarchy, clutter, page layout
- `references/navigation_wayfinding.md` — nav placement, breadcrumbs, search, "where am I" cues
- `references/forms_input.md` — labels, fields, defaults, validation, form flow
- `references/feedback_errors_system_state.md` — feedback, error prevention/recovery, slips vs mistakes, system-state visibility

Each file has a glossary, principles, FACT → RULE entries, and a checklist table. **Bold** items are high-confidence (multi-source) — weight violations of these highest. Items marked CONFLICT have two defensible positions; present both rather than picking one.

## Workflow

1. Establish context: what is the screen for, who uses it, what is the user's likely task? If unstated and it matters, ask.
2. Walk the buckets in order — scannability → navigation → forms (if any input present) → feedback/errors. For each, scan the file's principles and checklist against the UI.
3. For every violation, record: what you observed, the principle violated (quote or paraphrase it, with its source id, e.g. `dont-make-me-think-029`), severity, and a concrete fix.
4. Also note what the design does well when it clearly follows a **high-confidence** principle — reviews land better and prevent "fixes" that break working parts.
5. Output findings grouped by bucket, ordered by severity within each. Severity scale: blocker (user cannot complete task), major (frequent friction or errors), minor (polish).

## Rules

- Every finding cites a principle from the references. No citation → not a finding; cut it or flag it explicitly as opinion.
- Judge against the user's task, not aesthetics. The tie-breaker throughout the knowledge base: does this make the user think?
- Checklist tables contain concrete, testable items — prefer them for pass/fail judgments; use principles for explaining *why*.
- For visual-craft issues (exact spacing, contrast ratios, type sizes), defer to the `ui-craft` skill; note the issue and point there.
