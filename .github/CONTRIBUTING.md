# Contributing

Thank you for helping. English and Portuguese are both fine.

## The most useful help

FanSentry was only tested on the Dell G15 5515. If you have another Dell G or Alienware laptop, send a [model report](https://github.com/RyanLucasC/FanSentry/issues/new?template=model-report.yml).

For a security problem, follow the [security policy](SECURITY.md) instead of opening an issue.

## Changing the code

1. For anything bigger than a small fix, open an issue first so we can agree on the idea.
2. Build and test on Windows 11 with [Rust](https://rustup.rs) and Microsoft's C++ tools.
3. Try the change in the simulator, which needs no Dell laptop: `cargo run -p fansentry-tray -- --simulate load`. The [README](../README.md#try-it-without-the-laptop) lists the other scenarios.
4. Run the same checks as GitHub before you open the pull request:

   ```powershell
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   ```

## Rules

- **Do not add or change commands sent to the laptop without agreeing on it in an issue first.** They control the cooling. The allowed ones are in section 5 of the [plan](../PLAN.md).
- Every text on screen exists in English, Brazilian Portuguese and Spanish.
- Add a dependency only when it is really needed.
- Do not copy code from projects with another license, such as GPL.
