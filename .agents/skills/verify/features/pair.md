# pair

A person pairs two computers once, by checking that both show the same code, and from then on they connect by themselves until the person unpairs them.

- Code: [pair.rs](../../../../crates/seam-cli/src/pair.rs), [unpair.rs](../../../../crates/seam-cli/src/unpair.rs), [network.rs](../../../../crates/seam-net/src/network.rs), [pairing tests](../../../../crates/seam-net/tests/pairing.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-pairing.ps1`

## Sub-features

- `seam pair` waits for another computer, for at most two minutes, and stops soon after the command does.
- `seam pair <name>` calls a computer on the local network. `seam pair <address>` calls one anywhere, with an optional port.
- Both show a code and ask whether the other shows the same one. Both people have to say yes, and only what is typed after the code appears counts.
- `seam pair --json` prints one line for each step, and reads `yes` or `no` as a line of input.
- Paired computers connect again after a restart or a new address.
- `seam unpair <computer>` removes a paired computer, closes its connection and ends what it was doing. If it had permissions, an administrator then approves taking them away.

## How to get to it (user POV)

Start `seam-app` on both computers. Run `seam pair` on one and `seam pair <its name>` on the other, compare the codes, and answer `y` on both.

## Driving it with PowerShell

The driver runs a desktop, a laptop and a stranger on this computer. It pairs the first two, restarts one, and checks that the stranger is refused when nobody is waiting, when a person says no, and when it claims to be paired already. Then it pairs a second computer with the laptop's name, and unpairs each of them.

`scripts/drive-pairing.ps1 -OnTheNetwork` does the same by name on the real network, and restarts the laptop on another port. CI runs it. On your own computer it makes Windows ask about the firewall.

## Gotchas

- A copy that listens on a loopback address is not announced, so it can only be paired by address.
- A computer that stops without saying goodbye still shows as connected for up to 9 seconds.
- Unpairing works on one side. The other computer keeps the pairing, shows as not connected and is refused, until it is unpaired there too.
- Two computers can have the same name. Commands then need the id from `seam computers --json`.
