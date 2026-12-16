# Security policy

PanelKit signs in to your game panel and can control your servers, so
security reports are taken seriously.

## Reporting a vulnerability

Please **do not open a public issue**. Report it privately instead:

1. Go to the [Security tab](https://github.com/rilbo/panelkit/security) of the repository.
2. Click **Report a vulnerability** and describe the problem, how to reproduce
   it and what an attacker could do with it.

You should get an answer within 7 days. Once a fix is released, you will be
credited in the release notes unless you prefer not to be.

**Never include real passwords, tokens, panel addresses or server IPs** in a
report. Use placeholders such as `srvXXXXXX.hstgr.cloud` or `203.0.113.10`.

## Supported versions

Only the latest release gets security fixes.

## What PanelKit stores

- Your password is never stored. "Stay signed in" keeps AMP's *remember token*
  in the system's secure storage (Keychain on macOS, Credential Manager on
  Windows).
- PanelKit talks only to the panel address you enter. It has no telemetry and
  no server of its own.
