# Each computer grants permissions, and agent names prove nothing

The controlled computer decides what each paired computer may do to it, and any program running as the signed-in user on an allowed computer can use that permission. An agent gives a name for its cursor and the log, but the name is not a security check. Per-agent keys would look stricter without being so, because a program running as the user could usually read another agent's key.

## Consequences

Allowing a computer means trusting everything that runs as the user there. That is why every permission starts off, why reaching the secure desktop is separate, and why changes need an administrator.
