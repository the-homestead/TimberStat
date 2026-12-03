## Summary

<!-- What does this change do, and why? Link the issue it resolves: "Fixes #123". -->

## Type of change

- [ ] Bug fix
- [ ] New feature
- [ ] Refactor or performance (no change in behavior)
- [ ] Documentation only
- [ ] Tests only
- [ ] CI, build or release

## How it was tested

<!-- Which tests did you add or run? Describe any manual testing, including the Windows version and the drive or folder you scanned. -->

## Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings` passes
- [ ] `cargo test --workspace --locked` passes
- [ ] `cargo deny check licenses` passes, if dependencies changed
- [ ] Tests added or updated for the behavior I changed
- [ ] Commit messages follow Conventional Commits
- [ ] `CHANGELOG.md` is not edited by hand (it is generated)
- [ ] No new `unsafe` outside `crates/diskprobe`, or each new block has a `SAFETY:` comment
- [ ] File operations preview, can be cancelled and report failures (if touched)

## Accessibility

- [ ] Not applicable (no visible UI change)
- [ ] New or changed controls can be reached and used with the keyboard, have a visible focus state and an accessible label
- [ ] Color is not the only signal for any new state
- [ ] I checked the change in the high-contrast theme, at a larger UI scale, or both, or explained why not

## Screenshots

<!-- For a visible change, add before and after screenshots, or a short recording. -->
