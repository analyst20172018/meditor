---
name: ui-craft
description: Concrete values for building UI. Use when asked "what spacing should I use", "pick a font size / type scale", "what color contrast is required", "style this button/input", "make this accessible", or when writing CSS/components and needing specific numbers for spacing, typography, color, states, or form controls.
---

# UI Craft

Supplies concrete, sourced values — spacing units, type scales, contrast ratios, touch-target sizes, state styling — for building interfaces. Use it while writing markup/CSS/components, not for evaluating finished designs (that's `ux-review`).

## Reference files

- `references/ui_craft_spacing_color_type_accessibility.md` — the main file: spacing systems, typography, color and contrast, accessibility, component states, visual consistency
- `references/forms_input_checklist.md` — concrete checklist for building form controls: labels, field sizing, defaults, validation behavior

Both files mark **high-confidence** (multi-source) items in bold — treat those as defaults you don't deviate from without reason. Items marked CONFLICT list two defensible positions; pick per context and say why.

## Workflow

1. Identify what's being built (layout, text block, form, interactive component) and any constraints (brand palette, existing type scale, platform).
2. Pull applicable values from the checklist tables first — they carry the exact numbers (sizes, ratios, minimums). Preserve the numbers as given; don't round or "adapt" them.
3. Use the Facts → Rules and Principles sections to resolve cases the tables don't cover, and to justify choices when the user asks why.
4. When building forms, apply `forms_input_checklist.md` item by item — it's short enough to run in full.
5. Cite the source id (e.g. `Practical-UI-042`) when the user asks where a number comes from.

## Rules

- Values come only from the reference files. If they don't cover something, say so and reason from the nearest stated principle — don't fabricate a number and attribute it to the knowledge base.
- Accessibility items are not optional polish; apply contrast and target-size values by default.
- If a requested style violates a **high-confidence** rule, build what was asked but flag the specific rule it breaks.
