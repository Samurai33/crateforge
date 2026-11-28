---
description: Run the release gate (write + run tests) before shipping
---
Follow `docs/TESTING.md` "Release gate checklist" steps 1–5 in order for the milestone in $ARGUMENTS.
Write the missing tests now, run them, fix bugs found (each fix its own commit `fix(...)`), and report a table:
step | status | failures fixed | remaining issues.
