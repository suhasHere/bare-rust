# Architecture

The design follows a dataflow architecture where multiple tasks
communicate by sending messages to each other. This system is built on
top of BSP (Board Support Package) that interface with the HAL 
(Hardware
Abstraction Layer), which in turn interacts with the hardware.

* Tasks:
  Tasks are individual units of work that are executed periodically.
  Each task has specific information such execution interval, time
  budget, and memory budget.

* Channel:
  Channels are used for inter-task communication. They allow tasks to
  send and receive messages asynchronously.

* Metrics:
  Metrics are used to monitor the performance and resource usage of
  tasks as well as any other metrics in the system as a hole. The
  MetricsTask is responsible for periodically printing these metrics
  to the console and then resetting them.

The following diagram shows the basic architecture of the applications
components.

```mermaid
block-beta
    columns 1
    block: BSP:1
        columns 4
        KeyboardTask
        TextEditTask
        ChatMochaTask
        CryptoTask
        RenderTask
        NetLinkTask
        MgmtLinkTask
        StatusTask
        RandomTask
        MetricsTask
      PttTask
      CodecTask
    end
    block: base:1
        columns 4
        TaskMgr
        Channel
        Metrics
    end
```
## Tasks

### Render 

Render keeps track of all the text and graphics that need to be on 
the screen. The screen is divided up into 20 bands. It then 
periodically renders all the text and graphics into a pixel buffer 
that covers just one band. That buffer is then send to the BSP 
Display module to be displayed on the screen. A band is drawn 
every 10 ms giving a worst case frame rate of 5 fps.The screen is 
240 by 320. The SDI interface supports up to 10 MHz. 

Render has display status icons near the top of the screen and has 
a main text region that is used for displaying text messages as 
well as the text input region. The text input region is used for 
displaying data from the keyboard task as the user types.

The data transferred to the LCD is 16 bit color (5R,6G,5B) and the 
display has a LUT to move it to 18 bit color (6R,6G,6B).  

## Data Flows

The following diagrams show the data flow between tasks for various
operation. The labels on the arrows show the message type used in
the channel for communication.

### Outbound Text Message Data Flow

```mermaid
flowchart LR
    A[Keyboard] -->|Keypress| B[TextEdit]
    B -->|TextInput| C[ChatMocha]
    B -->|print_input| J[Render]
    B -->|print_clear_input| J[Render]
    C -->|print| J[Render]
    C -->|MoqPublishObject| F[NetLink]
    F --> G[NET CPU]
```

### Inbound Text Message Data Flow

```mermaid
flowchart LR
    A[NetLink] -->|MoqObject| C[ChatMocha]
    A -->|CurrentTime| C
    C -->|print| J[Render]
```

### Chat and Roster Channels

ChatMocha publishes two tracks of this device, both named after its device ID:
its chat track, with the text that the user enters, and its roster track. When
the relay becomes ready it also gets the rosters of everyone in the room, on one
`SubscribeTracks` channel for the namespace of the roster tracks, and subscribes
to the chat tracks of the other devices, which it gets three ways:

- from the roster of each device: the roster of this device is ignored, and one
  with the status `departed` frees the channel of that device's chat track;
- from the configuration (none yet);
- from NET, which reports the tracks under the namespace of the chat room.

NetLink gives each track one of 32 channels, and the channel number says
nothing about the track. The tracks of this device take 3, which leaves 29 for
the chat tracks of other devices. When all 32 are in use, a new track takes the
channel of the oldest track from a less important source, in the order found
(from a roster or reported by NET), configuration, and the tracks of this
device. Messages are printed with the device ID of the sender in front, such as
`3< Hello`.

Once the roster track is ready and NET has sent the time, ChatMocha publishes
one roster object. It is JSON with the user ID, display name, device ID, time of
joining and status. For now the user ID is the device ID, and both are integers.
It is published again every 30 seconds, and each time that the relay becomes
ready, so that devices that connect later also get it.

Text that the user enters is published on its chat track, as a JSON message in the format of
section 4.3 of the MOCHA chat draft:

```json
{"msgId":"0f8b…","type":1,"ts":1715788800000,
 "sender":{"userId":3,"displayName":"Device 3","devId":3},
 "content":{"type":"text/plain","body":"Hello"},"prev":[]}
```

- `msgId` is a random version 4 UUID, as 32 hex digits. `ts` is in ms since 1970.
- The user ID and device ID are integers, as in the roster. The draft has strings.
- `prev` is always empty, as there is no space for message IDs after a long text.
- The JSON can have up to 384 bytes, and the payload up to 227 after it is compressed. That is
  usually enough for the 160 characters that can be entered. Text that does not compress well, or
  that has many characters to escape, may not fit. It is then shown on this device and logged, but
  not sent.

When a message arrives, the text of types 1 (text) and 2 (edit) is printed. An edit is
printed like a new message. Other types are only logged. A message that is not valid, or that
has another device ID than the one in the track name of its channel, is logged and ignored.

### Outbound Audio Data Flow

```mermaid
flowchart LR
    A[Audio] -->|AudOut| B[Codec]
    B -->|EncAudOut| C[PTT]
    C -->|AudMsgOut| D[Crypto]
    D -->|EncAudMsgOut| F[NetLink]
```

### Inbound Audio Data Flow

```mermaid
flowchart LR
    A[NetLink] -->|EncAudMsgIn| B[Crypto]
    B -->|AudMsgIn| C[PTT]
    C -->|EncAudIn| J[Codec]
    J -->|AudIn| K[Audio]
```

### Management Data Flow

The MgmtLink task speaks HALO to the MGMT CPU (`doc/halo-protocol.md`
§9). It answers the MGMT CPU's requests itself, and passes on its battery
and USB power notifications. The Status task uses `BatteryLevel` and
`UsbConnected`.

```mermaid
flowchart LR
    A[MgmtLink] -->|BatteryLevel| B[Status]
    A -->|UsbConnected| B
```

### Status Data Flow

The Status task keeps track of the status of the device and sets the LED
to show it. It also shows the time of day on the top row of the display. NET sends
the `CurrentTime` about once a minute, and the task counts on from that each
second.

```mermaid
flowchart LR
    A[Buttons] -->|PttButton| B[Status]
    A -->|AiButton| B
    C[MgmtLink] -->|BatteryLevel| B
    C -->|UsbConnected| B
    D[Crypto] -->|TxtMsgIn| B
    F[NetLink] -->|CurrentTime| B
    B -->|print_status| J[Render]
    E[Keyboard] -->|Keypress| B
```

### Random Number Data Flow

The Random task keeps the random number generator, an HMAC_DRBG, that the other
tasks use. At startup it is seeded from the hardware random number generator and
the extra random value in the EEPROM. The task then adds 4 bytes from the hardware
to it every 400 ms. Each button and key message below adds the time it arrived, but
not which button or key it was. CurrentTime adds the time in the message. Tasks get random numbers by calling `task_data.random.fill()` or `task_data.random.u128()`, not by
sending a message.

```mermaid
flowchart LR
    A[Buttons] -->|PttButton| B[Random]
    A -->|AiButton| B
    A -->|VolUpButton| B
    A -->|VolDownButton| B
    E[Keyboard] -->|Keypress| B
    F[NetLink] -->|CurrentTime| B
```

### Group Selection Data Flow

TODO - describe how the group selection works

### Remote Storage Data Flows

TODO - describe flows for remote storage

# nstd

The `nstd` crate (`crates/nstd`) holds small `no_std`, allocation-free
building blocks shared by the other crates, such as the fixed capacity
`nstd::vec::Vec<T, N>`.

# Board Support and Hardware Abstraction Layers

The following diagram shows how the applications uses modules from the
BSP layer which in turn use the HAL layer to interact with the
hardware.

```mermaid
block-beta
    columns 1
    Application
    block: BSP
      columns 7
      Display
      Keyboard
      Buttons
      Info
      Audio
      Console
      NetLink
      MgmtLink
      Led
      Debug
      Battery
    end
    space
    block: HAL
      SPI
      GPIO
      ADC
      I2C
      I2S
      UART
      PWM
    end
    block: Hardware
      ILI9341 ("LCD\nILI9341")
      Switches
      LED ("LED\nRGB")
      M24C02 ("EEPROM\nMC24C02")
      WM8960 ("Audio\nM8960")
      CH340 ("USB\nCH340")
      NetCPU ("NetCPU\nESP32")
      MgmtCPU ("MgmtCPU\nSTM32F072")
    end
    Keyboard --> GPIO
    Display --> SPI
    Display --> GPIO
    Led --> GPIO
    Led --> PWM
    Debug --> GPIO
    Audio --> I2S
    Audio --> I2C
    Info --> I2C
    Battery --> ADC
    Console --> UART
    Buttons --> GPIO
    NetLink --> UART
    MgmtLink --> UART
    SPI --> ILI9341
    UART --> NetCPU
    UART --> MgmtCPU
    I2C --> WM8960
    I2S --> WM8960
    I2C --> M24C02
    GPIO --> Switches
    GPIO --> LED
    PWM --> LED
    UART --> CH340
```


# Serial Links to NET and MGMT

The UI has a serial link to the NET CPU and another to the MGMT CPU. Each has three
layers:

| Layer       | NET link                    | MGMT link                  | Responsible for                                        |
|-------------|-----------------------------|----------------------------|--------------------------------------------------------|
| Task (`ui`) | `netlink_task.rs`, `moq.rs` | `mgmtlink_task.rs`         | TLV protocol: encoding and decoding messages           |
| BSP (`bsp`) | `netlink.rs`                | `mgmtlink.rs`, `BSP::init` | setting up the serial port: which pins, what baud rate |
| HAL (`hal`) | `uart.rs`, USART2           | `uart.rs`, USART1          | configuring the UART, sending and receiving bytes      |

The BSP knows nothing about the messages, and the HAL knows nothing about what is
connected to the UART. Once the port is set up, the tasks call `uart.rs` directly to
read and write bytes. The pins and baud rates for each board are in `board.rs`.

The MGMT link shares USART1 with the console, so `BSP::init` sets it up, using
`CONSOLE_BAUD`. `mgmtlink.rs` is only a placeholder.

> On this branch the NET link is different: it carries HALO frames
> (`doc/halo-protocol.md`), which USART2 moves by DMA, and ChatMocha calls
> `netlink_task::setup_channel`, `subscribe_namespace` and `publish_object` directly
> instead of sending a `Msg`. See `doc/halo-integration-design.md`. The sections below
> describe `main`.

## Sending

Tasks do not call the link tasks directly. They send a `Msg`, defined in `msg.rs`, and
`dispatch.rs` passes it to the `recv` function of the right task. For example, to
publish an object:

1. ChatMocha sends `Msg::MoqPublishObject`.
2. The dispatcher passes it to `netlink_task::recv`.
3. `netlink_task.rs` encodes it as a TLV and writes the bytes with `uart::write2`.

## Receiving

1. The UART interrupt in `uart.rs` puts each received byte in a ring buffer.
2. The `run` function of the link task reads the bytes and finds each complete TLV.
3. `parse_tlv` decodes the TLV. In `netlink_task.rs`, it uses `moq::decode` for
   `MoqChannelStatus`, `MoqGotObject` and `MoqObject`.
4. The result is sent as a `Msg`, which the dispatcher passes to the tasks that need it.

The MgmtLink task answers most requests from MGMT itself, without sending a `Msg`.

# Messages Between UI and NET

> On this branch the UI speaks HALO to NET instead, as specified in
> `doc/halo-protocol.md` and described in `doc/halo-integration-design.md`. This
> section describes the LINK messages of `main` and the C++ NET firmware, which HALO
> replaces.

The UI and NET CPUs are connected by a UART that runs at 460800 baud, with 8 data
bits, no parity and 1 stop bit. On the UI it is USART2.

In the UI, `netlink_task.rs` sends and receives these messages. It encodes the MoQ
messages to NET, and `moq.rs` decodes the ones from NET. See
[Serial Links to NET and MGMT](#serial-links-to-net-and-mgmt) for how the code is divided up. In
the NET firmware, the tags are in `ui_net_link.hh` and the MoQ formats are in
`ui_moq_messages.hh`.

## Framing

Every message has a 10 byte header and then a value:

| Field  | Bytes  | Description                                     |
|--------|--------|-------------------------------------------------|
| sync   | 4      | `LINK` in ASCII, which is `4C 49 4E 4B`         |
| tag    | 2      | which message this is, from the tables below    |
| length | 4      | number of bytes in the value, without the header |
| value  | length | depends on the tag                              |

All integers are unsigned and big endian, except inside `AudioFrame`.

A whole message is at most 255 bytes, so a value is at most 245 bytes. `AudioFrame`
and `CircularPing` do not have this limit in NET. If a length from NET is more than
255, the UI takes the header as garbage and looks for the next sync word. There is no
checksum, and messages are not acknowledged.

## Message Summary

UI to NET:

| Tag    | Decimal | Message            | Value                                  | Used by this UI |
|--------|---------|--------------------|----------------------------------------|-----------------|
| `0x60` | 96      | `CircularPing`     | any bytes                              | no              |
| `0x61` | 97      | `AudioFrame`       | channel ID (1), audio chunk            | no              |
| `0x64` | 100     | `MoqSetupChannel`  | channel ID (2), type (1), track name   | yes             |
| `0x65` | 101     | `MoqPublishObject` | object address (18), payload (0 to 227) | yes            |
| `0x66` | 102     | `MoqGetObject`     | object address (18)                    | yes             |

NET to UI:

| Tag    | Decimal | Message            | Value                                  | Used by this UI |
|--------|---------|--------------------|----------------------------------------|-----------------|
| `0x70` | 112     | `CircularPing`     | any bytes                              | no, logged as unknown |
| `0x71` | 113     | `AudioFrame`       | channel ID (1), audio chunk            | no, logged and dropped |
| `0x72` | 114     | `WifiStatus`       | connected (1)                          | yes             |
| `0x73` | 115     | `MoqRelayStatus`   | ready (1)                              | yes             |
| `0x74` | 116     | `MoqChannelStatus` | channel ID (2), state (1)              | yes             |
| `0x75` | 117     | `MoqGotObject`     | object address (18)                    | yes             |
| `0x76` | 118     | `MoqObject`        | object address (18), payload (0 to 227) | yes            |
| `0x77` | 119     | `CurrentTime`      | ms since 1970 (8)                      | yes             |

The numbers in brackets are sizes in bytes. Tags `0x62` and `0x63` are not used here,
as other firmware uses them for the start and end of audio.

The object address says which object a message is about:

| Field      | Bytes |
|------------|-------|
| channel ID | 2     |
| group ID   | 8     |
| object ID  | 8     |

## MoQ Messages

The usual order of the messages is:

```mermaid
sequenceDiagram
    participant UI
    participant NET
    NET->>UI: WifiStatus 1
    NET->>UI: CurrentTime
    NET->>UI: MoqRelayStatus 1
    loop for each channel
        UI->>NET: MoqSetupChannel
        NET->>UI: MoqChannelStatus
    end
    UI->>NET: MoqPublishObject
    Note over UI,NET: an object arrives from the relay
    NET->>UI: MoqGotObject
    UI->>NET: MoqGetObject
    NET->>UI: MoqObject
```

### MoqSetupChannel (0x64)

Tells NET which track a channel ID stands for. After this, both sides use only the
channel ID. It has to be sent before any other message that uses the channel ID. NET
publishes or subscribes to the track, and answers with `MoqChannelStatus`.

| Field                      | Bytes   | Description                           |
|----------------------------|---------|---------------------------------------|
| channel ID                 | 2       | chosen by the UI                      |
| channel type               | 1       | see below                             |
| number of namespace fields | 1       | the UI sends up to 7, NET accepts 32  |
| for each field: length     | 2       |                                       |
| for each field: bytes      | 1 to 16 |                                       |
| track name length          | 2       |                                       |
| track name                 | 0 to 32 | empty for subscribe tracks            |

The limits of 16 and 32 bytes are the ones of the UI. A field can not be empty.

The channel type says what the channel is used for:

| Value | Channel type     | Track name |
|-------|------------------|------------|
| 0     | publish          | not empty  |
| 1     | subscribe        | not empty  |
| 2     | subscribe tracks | empty      |

The UI uses publish for its own roster and chat tracks, subscribe for the chat tracks of
other devices, and subscribe tracks for the rosters of all the devices. For subscribe
tracks, the namespace fields are the start of the namespace of each track, so the client ID
is left out. NET then sends the objects of every track that matches on the channel.

### MoqPublishObject (0x65)

Asks NET to publish one object on the track of the channel. The value is the object
address and then the payload, which is the rest of the value. NET does not answer. If
the channel was not set up, NET logs an error and drops the object.


The payload is JSON, for both the chat and the roster channel. The first byte says how it is
encoded:

| First byte | Payload                                                          |
|------------|------------------------------------------------------------------|
| `{`        | JSON that is not compressed, where this is the first byte of it  |
| `A`        | version A: the rest is the JSON, compressed                      |

Version A is raw deflate from RFC 1951 with `DICTIONARY_A` in `json.rs` as the preset dictionary.
It can only have stored blocks and ones with the fixed Huffman codes, and the JSON can have up to
384 bytes. Any change to the dictionary needs a new version. An object with another first byte is
logged and ignored.

The UI can receive both. It sends what `SEND_SCHEME` in `chat_mocha_task.rs` says, which is version
A. Devices with older firmware can not read that.

### MoqGetObject (0x66)

Asks NET for one object. The value is the object address. NET answers with `MoqObject`
if the object is still in its cache. If it is not, NET only logs a warning, and the UI
gets no answer.

### MoqChannelStatus (0x74)

The state of the subscription of a channel. NET sends this as the answer to
`MoqSetupChannel`, and again each time that the state changes.

| Field      | Bytes | Description          |
|------------|-------|----------------------|
| channel ID | 2     |                      |
| state      | 1     | from the table below |

| State | Name    | Meaning                                                      |
|-------|---------|--------------------------------------------------------------|
| 0     | Unused  | the channel is not set up, NET does not send this            |
| 1     | Pending | waiting for the relay                                        |
| 2     | Ready   | subscribed                                                   |
| 3     | Error   | the subscription failed or the relay ended it                |

### MoqGotObject (0x75)

An object arrived from the relay, and is in the cache of NET. The value is the object
address. The UI asks for the payload with `MoqGetObject`. NET drops objects that have
a payload of more than 200 bytes, and does not tell the UI about those. The UI can send and
receive up to 227 bytes, so NET needs the same limit for the longest messages to arrive.

### MoqObject (0x76)

The answer to `MoqGetObject`. The value has the same format as the one of
`MoqPublishObject`.

## Status and Time Messages

### WifiStatus (0x72)

One byte, which is 1 when WiFi connected and 0 when it disconnected. NET sends this
when it changes.

### MoqRelayStatus (0x73)

One byte, which is 1 when the session with the relay became ready, and 0 when it
stopped being ready or failed to connect. The UI sets up all its channels again each
time that it gets a 1.

### CurrentTime (0x77)

The time as ms since 1970, in 8 bytes. NET sends this when it gets the time from a
server, and once a minute after that. NET does not connect to the relay before it has
the time.

## Messages That This UI Does Not Use

### CircularPing (0x60 and 0x70)

Tests the path through all three CPUs. The value can be any bytes, and each CPU passes
it on without a change. `0x60` is for the path MGMT to UI to NET to MGMT, and `0x70` is
for the path MGMT to NET to UI to MGMT.

### AudioFrame (0x61 and 0x71)

20 ms of audio, which is 160 bytes with 1 byte for each sample at 8 kHz. The integers
in the chunk are little endian.

The value of a frame for push to talk, which is 167 bytes:

| Field        | Bytes | Description                       |
|--------------|-------|-----------------------------------|
| channel ID   | 1     | 0 for PTT, not a MoQ channel ID   |
| type         | 1     | 1 for media                       |
| last chunk   | 1     | 1 if this is the last one, else 0 |
| audio length | 4     | 160, little endian                |
| audio        | 160   |                                   |

The value of a frame for a request to the AI, which is 171 bytes:

| Field        | Bytes | Description                       |
|--------------|-------|-----------------------------------|
| channel ID   | 1     | 1 for PTT to the AI               |
| type         | 1     | 2 for an AI request               |
| request ID   | 4     | little endian                     |
| last chunk   | 1     | 1 if this is the last one, else 0 |
| audio length | 4     | 160, little endian                |
| audio        | 160   |                                   |

NET publishes everything after the channel ID. In the other direction it sends what it
got from the relay after a channel ID, which is always 0 for now.

# Messages Between UI and MGMT

> On this branch the UI speaks HALO to MGMT instead, with the messages of §9 of
> `doc/halo-protocol.md`, and its log lines are HALO `Log` frames. This section
> describes the LINK messages of `main`, which the MGMT firmware and `ctl` still use
> until they switch.

The UI and MGMT CPUs are connected by a UART with 8 data bits, no parity and 1 stop
bit. On the EV19 board it runs at 1000000 baud. On the UI it is USART1.

Most of the requests come from the `ctl` program on a computer that is connected to
MGMT over USB. MGMT passes those on to the UI, and passes everything from the UI back
to `ctl`. MGMT only makes `BatteryLevel` and `UsbConnected` itself.

In the UI, `mgmtlink_task.rs` receives and answers these messages. See
[Serial Links to NET and MGMT](#serial-links-to-net-and-mgmt) for how the code is divided up. The
MGMT firmware and `ctl` are in the `link` repository, where the tags are in
`protocol.rs`.

## Framing Between UI and MGMT

Every message has the same 10 byte header as the ones between UI and NET, and then a
value:

| Field  | Bytes  | Description                                      |
|--------|--------|--------------------------------------------------|
| sync   | 4      | `LINK` in ASCII, which is `4C 49 4E 4B`          |
| tag    | 2      | which message this is, from the tables below     |
| length | 4      | number of bytes in the value, without the header |
| value  | length | depends on the tag                               |

All integers are unsigned and big endian.

The UI accepts a value of at most 16 bytes. If the length is more than that, or if the
sync word is wrong, the UI logs an error and drops all the bytes that it has received
so far. There is no checksum.

The UI also uses this UART as its console, so `Log` messages are sent between the others.
The receiver has to skip everything that comes before a sync word.

## Message Summary Between UI and MGMT

MGMT to UI:

| Tag    | Decimal | Message          | Value                  | Answer from the UI       |
|--------|---------|------------------|------------------------|--------------------------|
| `0x20` | 32      | `Ping`           | any bytes (0 to 16)    | `Pong`                   |
| `0x22` | 34      | `GetVersion`     | none                   | `Version`                |
| `0x23` | 35      | `SetVersion`     | hardware version (4)   | `Ack`                    |
| `0x24` | 36      | `GetSframeKey`   | none                   | `SframeKey`              |
| `0x25` | 37      | `SetSframeKey`   | key (16)               | `Ack`                    |
| `0x3B` | 59      | `BatteryLevel`   | percent (1)            | none                     |
| `0x80` | 128     | `SetExtraRandom` | random bytes (16)      | `Ack`                    |
| `0x81` | 129     | `GetDeviceId`    | none                   | `DeviceId`               |
| `0x8E` | 142     | `UsbConnected`   | connected (1)          | none                     |
| `0x8F` | 143     | `SetDeviceId`    | device ID (4)          | `Ack`                    |
| `0x90` | 144     | `GetExtraRandom` | none                   | `ExtraRandom`            |

UI to MGMT:

| Tag    | Decimal | Message       | Value                       | Answer to                    |
|--------|---------|---------------|-----------------------------|------------------------------|
| `0x30` | 48      | `Pong`        | the bytes from the `Ping`   | `Ping`                       |
| `0x32` | 50      | `Version`     | hardware version (4)        | `GetVersion`                 |
| `0x33` | 51      | `SframeKey`   | key (16)                    | `GetSframeKey`               |
| `0x34` | 52      | `Ack`         | none                        | a set request that was done  |
| `0x35` | 53      | `Error`       | reason, as text             | a request that was not valid |
| `0x37` | 55      | `Log`         | text for the log            | none, sent at any time       |
| `0x42` | 66      | `DeviceId`    | device ID (4)               | `GetDeviceId`                |
| `0x43` | 67      | `ExtraRandom` | random bytes (16)           | `GetExtraRandom`             |

The numbers in brackets are sizes in bytes. Any request except `Ping` gets an `Error`
instead if its value has the wrong length, and so does a `SetVersion` that is out of range.

The tags from `0x80` are shared by both directions, and are not used on any other link.

## Requests to the UI

The UI answers each request once, in the order that they arrive. An answer does not say
which request it is for, so wait for the answer before sending the next request.

The values are kept in the EEPROM of the UI. If the UI can not read or write the EEPROM
then it panics, and there is no answer. On a board that has no EEPROM, all the values
are 0. A set request still gets an `Ack` there, but nothing is stored.

### Ping (0x20) and Pong (0x30)

Checks that the UI is running. The value can be any 0 to 16 bytes, and `Pong` has the
same bytes.

### GetVersion (0x22), SetVersion (0x23) and Version (0x32)

The hardware version, as a 4 byte integer. `SetVersion` only accepts 12 to 200, and gets
an `Error` with the reason `version` for anything else.

### GetSframeKey (0x24), SetSframeKey (0x25) and SframeKey (0x33)

The SFrame key, which is an AES-128 key of 16 bytes. This is a secret and the UI never
logs it, but it is not encrypted on this link.

### GetDeviceId (0x81), SetDeviceId (0x8F) and DeviceId (0x42)

The device ID, as a 4 byte integer. Any value is accepted, but only devices with ID 0 to
9 can send chat text. ChatMocha uses a new ID from the next time that the relay becomes
ready.

### GetExtraRandom (0x90), SetExtraRandom (0x80) and ExtraRandom (0x43)

16 random bytes that are part of the seed of the random number generator. This is also a
secret that the UI never logs. A new value is only used after the UI restarts.

### Ack (0x34)

A set request was done. This has no value.

### Error (0x35)

A request was not valid, and nothing was changed. The value is a short ASCII text with
the reason, which is not terminated by a 0:

| Reason    | Meaning                                       |
|-----------|-----------------------------------------------|
| `length`  | the value has the wrong length for this tag   |
| `version` | the hardware version is not from 12 to 200    |

### Log (0x37)

One line of the log of the UI, without a line ending. It is at most 128 bytes.

## Panics and Faults

When the UI panics or the CPU has a fault, it turns the LED red, sends its last `Log`
messages and then stops until it is reset.

The first message says what happened, and is followed by one or two with a backtrace, such
as `ERROR BT 08001097 08001d1b 0800deaf`. It has the function  
addresses in hex.

The `addr2line` crate shows the function and line of each address. Install it once, and then
give it the addresses and the ELF file, which has to be from the exact same build:

```sh
addr2line -afipCe target/thumbv7em-none-eabihf/debug/ui 08001097 08001d1b 0800deaf
```

Do not use `arm-none-eabi-addr2line`, as it often has no line for the first address.

The addresses are found with frame pointers, which `crates/ui/.cargo/config.toml` turns on.
If the stack is damaged, the backtrace can be short or missing.

## Reports from MGMT

The UI does not answer these. If the value is not valid, the UI logs an error and
ignores the report. MGMT only sends these on boards where it can measure them.

### BatteryLevel (0x3B)

One byte, which is the charge of the battery from 0 to 100 percent. MGMT sends this
after the UI starts, every 45 seconds, and when USB is disconnected.

### UsbConnected (0x8E)

One byte, which is 1 when USB power is connected and 0 when it is not. MGMT sends this
when it changes, and also 60 seconds after the last time that it sent this.

## MGMT Messages That This UI Does Not Support

These tags are defined in `protocol.rs` in the `link` repository. This UI logs a warning
and does not answer if it gets one of the first group, and never sends the second group.

MGMT to UI:

| Tag    | Decimal | Message                | Value                             |
|--------|---------|------------------------|-----------------------------------|
| `0x21` | 33      | `CircularPing`         | any bytes, to pass on to NET      |
| `0x26` | 38      | `GetLoopback`          | none                              |
| `0x27` | 39      | `SetLoopback`          | loopback mode (1)                 |
| `0x28` | 40      | `GetStackInfo`         | none                              |
| `0x29` | 41      | `RepaintStack`         | none                              |
| `0x2A` | 42      | `GetLogsEnabled`       | none                              |
| `0x2B` | 43      | `SetLogsEnabled`       | 0 or 1 (1)                        |
| `0x2C` | 44      | `ClearStorage`         | none                              |
| `0x2D` | 45      | `GetVolume`            | none                              |
| `0x2E` | 46      | `SetVolume`            | volume (1)                        |
| `0x2F` | 47      | `AdjVolume`            | 0 down or 1 up (1), amount (1)    |
| `0x82` | 130     | `GetMicPreamp`         | none                              |
| `0x84` | 132     | `SetAudioTransmitMode` | transmit mode (1)                 |
| `0x85` | 133     | `SetMicPreamp`         | level (1)                         |
| `0x86` | 134     | `AdjMicPreamp`         | 0 down or 1 up (1), amount (1)    |
| `0x87` | 135     | `GetAudioTransmitMode` | none                              |
| `0x88` | 136     | `GetAudioReceivedPath` | none                              |
| `0x89` | 137     | `SetAudioReceivedPath` | receive path (1)                  |
| `0x8A` | 138     | `AudioFrame`           | audio to play                     |
| `0x8B` | 139     | `AudioStart`           | none                              |
| `0x8C` | 140     | `AudioEnd`             | none                              |
| `0x8D` | 141     | `BlasterSend`          | any bytes, up to 640, for testing |

UI to MGMT:

| Tag    | Decimal | Message                 | Value                              |
|--------|---------|-------------------------|------------------------------------|
| `0x31` | 49      | `CircularPing`          | the bytes that came from NET       |
| `0x36` | 54      | `Loopback`              | loopback mode (1)                  |
| `0x38` | 56      | `StackInfo`             | JSON                               |
| `0x39` | 57      | `LogsEnabled`           | 0 or 1 (1)                         |
| `0x3A` | 58      | `Volume`                | volume (1)                         |
| `0x3C` | 60      | `AudioTransmitMode`     | transmit mode (1)                  |
| `0x3D` | 61      | `AudioReceivedPath`     | receive path (1)                   |
| `0x3E` | 62      | `AudioStart`            | none                               |
| `0x3F` | 63      | `AudioEnd`              | none                               |
| `0x40` | 64      | `AudioFrame`            | channel ID (1), encrypted audio    |
| `0x41` | 65      | `AudioFrameUnprotected` | channel ID (1), audio              |
| `0x83` | 131     | `MicPreamp`             | level (1)                          |

No tag is used in both directions between UI and MGMT.

The modes are:

| Value | Loopback mode | Transmit mode | Receive path     |
|-------|---------------|---------------|------------------|
| 0     | off           | to NET        | none             |
| 1     | raw audio     | to `ctl`      | headphones       |
| 2     | A-law         | to both       | to `ctl`         |
| 3     | SFrame        |               | headphones and `ctl` |
