# Events Service

> Reference for implementing oxvif — not part of the crate. Shared types: [types.md](types.md).

- **WSDL:** https://www.onvif.org/ver10/events/wsdl/event.wsdl
- **Namespace:** `http://www.onvif.org/ver10/events/wsdl` (prefix `tev`); WS-BaseNotification
  types use `wsnt` (`http://docs.oasis-open.org/wsn/b-2`).
- **ONVIF Profile:** S / T
- **oxvif status:** ◐ implemented in `src/client/events.rs` — pull-point + push subscribe + consumer.

ONVIF events span several portTypes: the device `EventPortType`, the per-subscription
`PullPointSubscription` / `SubscriptionManager` (WS-BaseNotification), and the consumer-side
`NotificationConsumer` (`Notify`).

---

## Operations

| Operation | PortType | Purpose | oxvif | method |
|-----------|----------|---------|:----:|--------|
| GetEventProperties | Event | list topics + filter dialects | ✓ | `get_event_properties` |
| CreatePullPointSubscription | Event | create pull-point subscription | ✓ | `create_pull_point_subscription` |
| PullMessages | PullPointSubscription | poll queued events | ✓ | `pull_messages` |
| Renew | SubscriptionManager | extend subscription | ✓ | `renew_subscription` |
| Unsubscribe | SubscriptionManager | cancel subscription | ✓ | `unsubscribe` |
| SetSynchronizationPoint | PullPointSubscription | force property sync | ✓ | `set_synchronization_point` |
| Subscribe | NotificationProducer | push (base-notification) subscribe | ✓ | `subscribe` |
| Notify (consumer) | NotificationConsumer | receive pushed `Notify` | ✓ | `notification_listener` |
| _(poll loop helper)_ | — | continuous stream | ✓ | `event_stream` |
| GetServiceCapabilities | Event | event service capabilities | ✓ | `events_get_service_capabilities` |
| Seek | PullPointSubscription | replay events from a timestamp | ✓ | `seek_referenced_pull_point` |
| GetCurrentMessage | NotificationProducer | latest message for a topic | — | — |
| PauseSubscription | PausableSubscriptionManager | pause delivery | — | — |
| ResumeSubscription | PausableSubscriptionManager | resume delivery | — | — |
| AddEventBroker | Event | configure MQTT/event broker | — | — |
| DeleteEventBroker | Event | remove an event broker | — | — |
| GetEventBrokers | Event | list event brokers | — | — |

(`CreatePullPoint` / `DestroyPullPoint` / `GetMessages` from the raw `wsnt` PullPoint portType are
not used by ONVIF devices in practice — the ONVIF pull-point flow above is the relevant one.)

---

## Request / response detail

Rows marked ✓ above are implemented; the code is authoritative for them, and their entries
below are kept for reference.

#### GetServiceCapabilities
- **Req:** _(empty)_ · **Resp:** `Capabilities` `tev:Capabilities` [1]

`tev:Capabilities` — all members are **attributes**, all optional:

| Attribute | Type | Meaning |
|-----------|------|---------|
| `WSSubscriptionPolicySupport` | `xs:boolean` | WS-BaseNotification subscription policy supported |
| `WSPausableSubscriptionManagerInterfaceSupport` | `xs:boolean` | `PauseSubscription` / `ResumeSubscription` supported |
| `MaxNotificationProducers` | `xs:int` | max simultaneous notification producers |
| `MaxPullPoints` | `xs:int` | max simultaneous pull points |
| `PersistentNotificationStorage` | `xs:boolean` | notifications survive a reboot |
| `EventBrokerProtocols` | `xs:string` | space-separated broker protocols (e.g. `mqtt mqtts`) |
| `MaxEventBrokers` | `xs:int` | max configurable event brokers |
| `MetadataOverMQTT` | `xs:boolean` | metadata can be published over MQTT |

> **There is no `WSPullPointSupport` attribute here.** An earlier revision of this
> file listed one; it does not exist in `tev:Capabilities`. `WSPullPointSupport`
> is an **element** of `tt:EventCapabilities` — the *device-level*
> `GetCapabilities` sub-tree, a different operation — alongside `XAddr`,
> `WSSubscriptionPolicySupport` and
> `WSPausableSubscriptionManagerInterfaceSupport`. That is the one oxvif already
> parses into `EventsCapabilities::ws_pull_point`. Do not mirror that field name
> into the service-capabilities struct: on this operation the nearest question
> is answered by `MaxPullPoints`.

#### Seek (Profile G event replay)
- **Req:** `UtcTime` `xs:dateTime` [1]; `Reverse` `xs:boolean` [0..1] · **Resp:** _(empty)_

#### PauseSubscription / ResumeSubscription
- **Req:** _(empty body; addressed to the subscription manager EPR)_ · **Resp:** _(empty)_

#### GetCurrentMessage
- **Req:** `Topic` (`wsnt:TopicExpression`) [1] · **Resp:** current `Message` payload.

#### AddEventBroker
- **Req:** `EventBroker` `tev:EventBrokerConfig` [1] (Address, TopicPrefix, User, Password,
  CertificateID, PublishFilter, QoS, …) · **Resp:** _(empty)_

#### DeleteEventBroker
- **Req:** `Address` `xs:anyURI` [1] · **Resp:** _(empty)_

#### GetEventBrokers
- **Req:** `Address` `xs:anyURI` [0..1] · **Resp:** `EventBroker` `tev:EventBrokerConfig` [0..*]

Complex types (`tev:Capabilities`, `tev:EventBrokerConfig`, `wsnt:TopicExpression`,
`wsnt:NotificationMessageHolderType`): see event.wsdl / b-2.xsd.

_Source: event.wsdl operation list (fetched 2026-05); broker/seek field shapes are standard ONVIF —
verify against event.wsdl when implementing._
