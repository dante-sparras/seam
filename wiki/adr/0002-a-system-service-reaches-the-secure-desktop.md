# A SYSTEM service reaches the secure desktop

Windows only lets a few accounts, including LocalSystem, [open the secure desktop](https://learn.microsoft.com/en-us/windows/win32/winstation/desktops) or [capture it](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput). Seam therefore installs a service that runs as SYSTEM, and everything else runs in a normal app as the signed-in user. The two are separate from milestone 1, although the secure desktop comes in milestone 2, because splitting one program later would mean restructuring it.

## Consequences

The service is the most dangerous part of Seam. It does only what the normal app cannot do, and it checks permissions itself instead of trusting the app.
