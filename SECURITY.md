# Security Policy

## Supported versions

| Version | Supported |
|---------|-----------|
| 0.3.2   | Yes       |
| 0.3.1   | No        |
| 0.3.0   | No        |
| 0.2.0   | No        |
| 0.1.0   | No        |

0.3.2 is the supported GitHub release. Older tags and commits are history, not a supported line.

## Reporting a vulnerability

Open a private vulnerability report on this GitHub repository
(Security, then Report a vulnerability). Do not put the details in a
public issue.

There is no separate mailbox for reports. Do not send a home address,
a personal mailbox, or a token path.

Include what you ran, the version or commit, and what you expected.
A save file helps when the bug is in a loaded game. Strip anything
that identifies you if you do not want it in the fix.

### Response

There is no paid desk and no emergency line. We read private reports
and aim to acknowledge one within 7 days. A valid fix ships in a
later release. We do not promise a clock inside that.

## What this program touches

Portlight Bounty is a local game. The simulation does not open a
network connection. The Godot chart does not phone home. There is no
account, no telemetry, and no crash uploader.

One thing can listen, and only when asked. Started with
`--playtest-port=N`, the chart's playtest bridge accepts one client on
`127.0.0.1:N`, so a local test driver can read the screen and press its
buttons, including Save and Load. It is not reachable from another
machine and it has no password, so any program on the same computer
can drive a game that was started with that flag. Without the flag no
port is opened.

Data it writes: a version-12 or version-13 save, in a folder you choose
from the chart, or in the directory you pass to `portlight script --save-dir`
and `portlight load`. The chart's default folder is `saves/` under
the working directory.

Data it reads: the embedded content catalog, your save, and the script
file you name. It does not read credentials, a mailbox, or a home
directory on purpose.

The Python oracle in CI checks the public Portlight repository out at
a pinned commit. That job is CI, not the game.

## Out of scope

Godot editor bugs, a stolen copy of a third-party model weight, and
material that is not shipped in this repository or is owned by a third
party. Those stay with their owners.
