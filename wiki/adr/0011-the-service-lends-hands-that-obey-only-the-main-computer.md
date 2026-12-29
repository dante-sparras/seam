# The service lends hands that obey only the approved main computer

Windows keeps a normal program from hooking or sending input while a program that runs as administrator is in front. The shared mouse has to work there, so the service starts a helper as SYSTEM on the person's desktop, and the app hands it everything it gets. The helper does not trust the app, because any program of the person could pretend to be it. What comes from the main computer is sealed from end to end with TLS, and the helper obeys it only when the key belongs to a computer that has `share` in the part of the registry that only administrators can change.

## Consequences

- A program on the controlled computer cannot use the helper to click in administrator programs, because it cannot seal messages as the main computer.
- On the main computer, a program of the person can ask the helper to take the mouse and keyboard, and then sees what the person types while the pointer is away. The person notices, because their own pointer is gone. Agents have no way to ask for it.
- Without the service, the app does the same work itself, and stops at administrator programs.

## Considered Options

- **Running the whole app as administrator:** simple, but then everything agents reach through it would be too.
- **A program with `uiAccess`:** the way Windows offers for this, but it needs a signed program, and Seam's releases are unsigned.
- **A helper that takes plain orders from the app:** any program could then click through it past Windows' protection.
