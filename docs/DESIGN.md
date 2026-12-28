# PKLab public website — visual system

## Direction

The website is a pale indigo ink basin: a single readable surface, shaped by quiet water contours and sharp, dark ink. The product's actual interface and real feature captures remain the proof; the site does not simulate or redraw them. This replaces the previous yellow-and-black comic treatment.

## Palette

- Paper: `#f5f7fb`
- Water: `#e8edf7`
- Main ink: `#171d2b`
- Secondary ink: `#46516a`
- Indigo: `#263d79`
- Deep indigo: `#18264f`
- Rules: `#aab6d0`
- Confirmed status: `#176345`

Use broad paper and indigo fields, not scattered accent decoration. Body text and controls maintain readable contrast; colour never carries status alone.

## Type

- Display and navigation: Hanken Grotesk, with sans-serif fallbacks.
- Body and long-form help: Atkinson Hyperlegible, with Hanken Grotesk fallbacks.
- Headings are upright, compact, and high contrast against the spacious page rhythm.

## Composition and components

- A slim paper navigation keeps the language selector and Windows download accessible.
- The home opening puts the offer, primary download, and authentic PKLab screenshot above the fold on narrow screens as well as wide ones.
- The product demo, feature selector, supported-game index, FAQ, and privacy/help reader each keep their existing content and behavior.
- Sections alternate water and deep-indigo surfaces; thin rules and open space organize content instead of stacked card grids.
- The help sidebar is a scannable index; article copy stays in a constrained reading measure.
- Real product screenshots are not recoloured or redrawn.

## Interaction, motion, and adaptation

- Existing navigation, download paths, locale switching, feature tabs, FAQ disclosures, demo, and help search remain functional.
- The screenshot carousel supports pointer, Enter, and Space; it pauses while focused.
- Motion is limited to brief image settling and transitions. `prefers-reduced-motion` disables authored motion; content remains visible without it.
- At tablet and phone widths, the home action moves before its screenshot, feature navigation and content stack, game families become a single column, and the help index becomes an expandable section.

