# Contributing to PC TV

Start with the [development setup](docs/development.md). The [extension guide](docs/extending.md) walks through common changes. Check the [plan](docs/plan.md) for related issues and the [requirements](docs/requirements.md) for the intended behavior.

## Commits

- Keep each commit focused on one change. Include the relevant tests, translations and documentation with it. Leave unrelated formatting and local files out.
- Write an English subject that starts with a verb and describes the effect, for example `Keep the selected website in focus after editing`. Explain the reason in the body when the tradeoff needs context.
- Review the staged diff with `git diff --cached`. Keep builds, installer images, personal media and generated preview files out of the commit. Use a clean profile for screenshots intended for documentation.

## Testing

Run commands from the workspace root in Linux or WSL 2. For code changes, start with the affected package and run `cargo test --workspace --locked` before submitting. Include a regression case for a bug fix where practical. GitHub runs the same command for every pull request, and a syntax check of the shell scripts. It runs neither the checks in the table that need a screen nor `check-locales.py`.

| Change | What to check |
|---|---|
| Shared rules or messages | Run `cargo test --locked -p tv-core`. Supply simulated readings and time for RAM tests. Keep real host processes running. |
| Menu or translations | Try keyboard and mouse navigation in [design preview](docs/development.md#design-preview). Run `python3 scripts/check-locales.py` and check both text directions. See the [translation guide](docs/languages.md). Use the real menu for saved state and external apps. |
| Phone or Chrome | Exercise the affected action in a live session. Check pairing and revocation for remote changes. See the [optional graphical tests](docs/development.md#tests) and individual test prerequisites. |
| Installer or session | Use a VirtualBox disk, blank and with another system on it, and turn the network off. Remove the ISO after installation and check startup and restart. The [checklist for 0.3](docs/testing-0.3.md) has the steps. Keep the automatic installer confined to the test VM. |
| HDMI, sleep or performance | Follow the [measurement protocol](docs/plan.md#measurement-protocol) on the target hardware. Identify VM results separately. |
| Documentation | Review the rendered pages, links, screenshots and commands against the current source. |

In the pull request, link the issue, explain the behavior change and list what you ran, the results and any checks still pending. For a visible change, include a screenshot or brief reproduction steps.
