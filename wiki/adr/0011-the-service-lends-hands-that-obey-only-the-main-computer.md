# The service lends hands that obey only the approved main computer

Windows keeps a normal program from hooking or sending input while a program that runs as administrator is in front. The shared mouse has to work there, so the service starts a helper as SYSTEM on the person's desktop, and the app hands it everything it gets. The helper does not trust the app, because any program of the person could pretend to be it. It checks these things itself, against the part of the registry that only administrators can change:

- **Input from another computer** is sealed from end to end with TLS. The helper obeys it only when the key belongs to the main computer and that computer has `share`.
- **Taking the mouse and keyboard of this computer** needs an approval on this computer, `seam sharing on --administrator-programs`. Without it, the main computer works without the helper and stops at administrator programs.
- **Where the monitors are** it reads from Windows, not from the layout that the app sends.

## Consequences

- A program on the controlled computer cannot make the helper type or click, because it cannot seal messages as the main computer. It can hold back what the person really sent, move the pointer meanwhile as any program can, and hand a click over later. So it can choose where a real click lands.
- A program there can also answer the main computer in place of the app, and read what the person types to that computer. It gets no administrator rights from that.
- Where capturing is approved, any program of the person can ask for it, and see what is typed in administrator programs. The question says so.
- A program that takes the key of the main computer's app can act as the main computer everywhere it has `share`.
- The app asks for the helper again every 10 seconds, so an updated or restarted service is used again by itself. A helper that is ended lets go of all keys first.

## Considered Options

- **Running the whole app as administrator:** simple, but then everything agents reach through it would be too.
- **A program with `uiAccess`:** the way Windows offers for this, but it needs a signed program, and Seam's releases are unsigned.
- **A helper that takes plain orders from the app:** any program could then click through it past Windows' protection.
- **A key for each service that the other computer pins:** it would close the gaps above, but needs an approval on both sides for each pair of computers. It can be added later without changing how the mouse crosses.
