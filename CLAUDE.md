# FanSentry

Lightweight temperature and fan monitor for Dell G and Alienware laptops, in Rust. Only the Dell G15 5515 was tested on real hardware. The full plan is in `PLAN.md`: read it before starting.

## How to work

- Talk to the maintainer in Brazilian Portuguese, in plain language. Code, comments, commits and documentation are in English.
- Every text the user sees exists in English, Brazilian Portuguese and Spanish: `tr`, `trf!` or `Lang.t`.
- Do **one stage of the plan per chat** and stop at the end of it. The usage limit is short: avoid unnecessary research and reading.
- Tick the boxes in `PLAN.md` as tasks are finished and verified.

## Hardware safety

The fans of this laptop have already gotten stuck and caused shutdowns from heat. So:

- Up to Stage 3, **read-only**. Use only the method + operation pairs listed in section 5 of the plan.
- Never call `Thermal_Control` or `GameShiftStatus` with operation `0x01` without the user's explicit approval in Stage 4. The fan curve (Stage 5) requires another approval.
- `Thermal_Control` and `GameShiftStatus` `0x01` must not be called from PowerShell or test scripts either.
- Do not disable or stop AWCC or Dell services.
- Do not install a custom driver or turn off Windows protections.

## Code

- Do not copy code from nullware, tcc-g15 (GPL-3.0) or alien-tools.
- Test in the simulator first, then on the laptop.
- New dependencies only when needed.
- Screens follow section 12 of the plan and `docs/brand/IDENTITY.md`.
