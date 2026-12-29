# ref-slop-scan
Deterministic AI-slop scanner organelle. No LLM in hot path, no network/clock/randomness; same input -> same findings.
Rules: purple/blue gradient, glassmorphism, rounded-everywhere, default Inter, emoji icons, buzzword copy, lorem, generic buttons, img alt, div-onclick, focus removal/absence, positive tabindex, zoom-disabled, missing viewport, transition-all, em-dash density, SaaS pricing tiers, WCAG contrast ratio.
Generative residue (taste/opinion/specificity quality): UNKNOWN by design, human/LLM auditor layer.
Usage: `cargo run -p ref-slop-scan -- [--json] [--threshold N] <file>...` exit 1 at/above threshold (default 16/30).
