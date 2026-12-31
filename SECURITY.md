# Security policy

## Supported versions

| Version | Security fixes |
| --- | --- |
| 0.20.x / oxvif-cli 0.20.x | Supported |
| 0.19.x / oxvif-cli 0.19.x | Supported |
| 0.18.x / oxvif-cli 0.18.x | Supported |
| 0.17.x / oxvif-cli 0.17.x | Supported |
| 0.16.x | Supported |
| oxvif-cli 0.16.x | Supported |
| 0.15.x and older | Not supported |
| Development branches / untagged builds | Preview only; not a supported release |

This table is updated at each public release. Commercial support, if offered,
is governed by its separate written support policy and does not expand the
open-source support window implicitly.

## Reporting a vulnerability

Please do not open a public issue for a suspected vulnerability. Use GitHub's
[private vulnerability report](https://github.com/smiti1642/oxvif/security/advisories/new)
and include the affected version, platform, impact, minimal reproduction, and
whether credentials or device mutation are involved. Do not send live camera
credentials, private keys, or unsanitized captures.

We aim to acknowledge a complete report within five business days, establish
severity and next steps within ten business days, and coordinate disclosure
after a fix or mitigation is available. These are response targets, not a
guaranteed service-level agreement.

## Trace logging in 0.9.4 to 0.17.1

At `trace` level (target `oxvif::client`), oxvif 0.9.4 to 0.17.1 wrote every
SOAP request with its URL, and every response, in full. 0.18.0 logs only the
action, byte counts, elapsed time and error class. Only an application that
enabled `trace` for oxvif recorded the old output; the `oxvif` CLI never did.
Such logs can contain WS-Security password digests, which can be replayed while
the device accepts their timestamp, and the plaintext password of any account
created or changed with `create_users` or `set_user`. If you kept such logs,
restrict or delete them, and change the passwords of the accounts they cover if
others may have read them. See
[Logging and privacy](LIBRARY_GUIDE.md#logging-and-privacy).

## Security boundaries

- The CLI never accepts passwords in URL userinfo and never stores secrets in
  `devices.toml`.
- `oxvif-cli` uses Windows Credential Manager, macOS Keychain, or Linux
  Secret Service according to the host platform. No platform falls back to
  plaintext storage. `oxvif serve --credentials-dir` reads secrets from a
  directory that the operator names and manages; oxvif never writes there.
- `oxvif serve` listens on loopback, requires a token for everything except its
  liveness probe, and accepts registry IDs only, never an address.
- Diagnostic output and verbose stderr must not contain passwords,
  authorization headers, WS-Security material, or URI userinfo.
- Read-only diagnostics are not a guarantee that a device or network is safe.
