# Computers talk over QUIC, and a computer is its key

Paired computers keep one QUIC connection, which is encrypted with TLS 1.3. Each computer makes a key the first time it runs, and that key is its identity: there are no certificates, names or passwords to check. Both sides prove their key on every connection, and a key that is not paired is refused before anything else it says is read. The one exception is a computer that its person has asked to wait for pairing.

QUIC sends mouse movement, screenshots and clipboard side by side, so a large screenshot does not hold up the pointer the way it would on one TCP connection.

A six-digit code is short enough to guess, so pairing makes guessing useless. Each side adds a random number to the code, and the calling side commits to its number before it sees the other. Someone in the middle therefore has a chance of one in a million per try, and a failed try shows as two different codes. A call that breaks off before the code is shown also counts as a try, and waiting ends after three of them. Do not let a waiting computer accept calls without a limit, because then someone could keep trying until the codes match.

## Considered Options

- **TLS over TCP:** simpler and passes more firewalls, but one lost packet holds up everything behind it.
- **Typing the code on the other computer:** also safe with a password-based key exchange, but it is more work for the person, and those libraries are less widely used than TLS.
