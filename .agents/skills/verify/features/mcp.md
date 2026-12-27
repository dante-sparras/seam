# mcp

An agent uses the commands for agents as tools of an MCP server, and gets screenshots as pictures it can see.

- Code: [mcp.rs](../../../../crates/seam-cli/src/mcp.rs), [pictures.rs](../../../../crates/seam-cli/src/pictures.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-mcp.ps1`

## Sub-features

- `seam mcp` is an MCP server on standard input and output. The program that runs the agent starts it.
- The tools are `computers`, `check`, `screenshot`, `windows`, `elements`, `click`, `type`, `press`, `scroll`, `real_click`, `real_type`, `real_press` and `real_scroll`. They need the same permissions as the commands, and give the same reasons when they fail.
- `screenshot` gives each picture a number. To click in it, the agent gives that number and a position in the picture. When the monitors changed since then, nothing is clicked.
- A picture is at most as large as models see without shrinking it, which is 1456x819 for a 16:9 monitor. `part` takes a new picture of a piece of an earlier one, which shows more detail.
- `--agent <name>`, or `SEAM_AGENT`, names the agent for all its calls, and the tools then take no other name. Without it, the agent gives its name in each call.
- When the client cancels a call or goes away, what it was doing ends on the other computer too.
- An argument that a tool does not have is refused, so that nothing happens in another way than the agent meant.

## How to get to it (user POV)

Pair two computers and allow `see` and `control` on the one to work on. On the other, add the server to an agent, such as with `claude mcp add seam -- seam mcp`, and ask the agent to list the computers.

## Driving it with PowerShell

The driver needs Node.js. It installs the official TypeScript client, pinned in `scripts/mcp-client`, into `target/mcp-client`, and talks to `seam mcp` through it. As a normal user it checks the tools, the names and the refusals. In CI it also reads, types and clicks in a real window, clicks at a position in a picture and in a part of one, cancels a call, ends the client during another, and changes the monitor under a picture. CI keeps the picture that the agent got as `target/mcp.png`.

## Gotchas

- Pairing, permissions and the log are for the person, so they are not tools.
- Two agents that share a name disturb each other. Start the server with a name only when one agent at a time uses it.
- Numbers of pictures are good only in the server that gave them, and only for its last 200.
- `seam screenshot` saves the picture in full size, and its positions fit `seam click --at`, not the tools.
- Clients often give up on a call after 60 seconds, so a `wait` near that can be cancelled.
- Cancelling an action in the background stops cua-driver, so the agent has to read the window again for new element ids.
