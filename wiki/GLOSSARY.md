# Seam

Seam shares one mouse and keyboard between several computers, and lets AI agents see and control those computers alongside the person using them.

## Computers

**Computer**:
A machine that runs Seam and has been through **Pairing** with at least one other.
_Avoid_: Screen, client, server, host, node, peer, device

**Home computer**:
The **Computer** whose physical mouse and keyboard the person is using now.
_Avoid_: Primary, server, main computer

**Pairing**:
The one-time act of making two **Computers** trust each other by comparing a short code shown on both.
_Avoid_: Linking, registration

**Link**:
The one encrypted connection that two paired **Computers** keep open.
_Avoid_: Session, channel, tunnel

**Monitor**:
One display of a **Computer**, known by a number that starts at 1 for the primary one.
_Avoid_: Screen, display

**Layout**:
The arrangement that says which **Computer** lies past each edge of another.
_Avoid_: Grid, map, topology

## The person

**Shared pointer**:
The person's one pointer and keyboard focus, which is on exactly one **Computer** at a time.
_Avoid_: Cursor, active screen

**Crossing**:
The **Shared pointer** moving from one **Computer** to the next, by an edge or a hotkey.
_Avoid_: Switching, jumping, handoff

**Person active**:
The state of a **Computer** that has received the person's own input within the idle time, whether from its own mouse and keyboard or through a **Crossing**.
_Avoid_: Busy, locked, in use

## Agents

**Agent**:
Any program that controls a **Computer** through Seam's CLI or MCP server instead of through the **Shared pointer**.
_Avoid_: Bot, user, client

**Agent cursor**:
The named marker that shows where an **Agent** is acting. It is separate from the **Shared pointer**.
_Avoid_: Agent pointer, second mouse

**Background action**:
An **Agent**'s action delivered to one window without moving the **Shared pointer** or changing focus.
_Avoid_: Virtual input

**Real input**:
An **Agent**'s action delivered as if from the **Computer**'s own mouse and keyboard, which only one party can use at a time.
_Avoid_: Foreground action, hardware input

**Permission**:
What a **Computer** lets **Agents** on another **Computer** do to it: see it, control it, or reach its **Secure desktop**.
_Avoid_: Grant, scope, role

**Stop hotkey**:
The keys that immediately end all **Agent** control of the **Computer** they are pressed on.
_Avoid_: Kill switch, panic key

**Secure desktop**:
The protected Windows screen that shows the login screen, the lock screen and UAC prompts.
_Avoid_: Winlogon, login desktop
