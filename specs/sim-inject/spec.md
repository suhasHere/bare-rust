# Simulator Event Injection Specification

Status: Draft
Owner: @suhasHere
Issue: #164

## 1. Scope
How a host test injects hardware events into the BSP when built for `board-sim`, so that tests
can drive the UI tasks without hardware. This is the first slice of #164. The USB transport that
injects the same events on a real device is a later slice. It reuses the `bsp::inject::Inject` API defined here.

Not covered yet: `data_from_link` (needs the link driver, #162) and `audio_from_mic`
(needs the audio driver, #171). Both stay unimplemented.

## 2. Requirements

### Keyboard
- **REQ-INJECT-001** `Inject::keypress(key)` MUST queue `key`. `Keyboard::get_key()` MUST return
  queued keys one per call, in the order they were injected.
- **REQ-INJECT-002** `Keyboard::get_key()` MUST return 0 when no injected key is waiting.
- **REQ-INJECT-003** The key queue MUST hold at least 16 keys. `keypress` on a full queue MUST
  return `false` and drop the new key, and keys already queued MUST be unaffected. Otherwise it returns `true`.
- **REQ-INJECT-004** Injecting key value 0 MUST be rejected (return `false`), because 0 means "no key".

### Buttons
- **REQ-INJECT-010** After `ptt_button_press()`, `Buttons::read_ptt()` MUST report pressed. After
  `ptt_button_release()`, it MUST report released.
- **REQ-INJECT-011** `read_ptt()` MUST report `changed = true` only on the first read after the
  injected state differs from the previous read.
- **REQ-INJECT-012** REQ-INJECT-010 and REQ-INJECT-011 apply equally to the AI button
  (`ai_button_press`, `ai_button_release`, `read_ai`).

### Battery
- **REQ-INJECT-020** After `set_battery_percentage(p)`, `Battery::get_battery_percentage()` MUST
  return `p`, with values above 100 clamped to 100.

### Lifecycle
- **REQ-INJECT-030** `Inject::init()`, which `BSP::init()` calls, MUST reset all injected state: empty key
  queue, both buttons released, battery 99 % (the value the simulator reported before injection existed).
- **REQ-INJECT-031** Builds for real boards MUST NOT contain the injection state, and their
  drivers MUST keep reading hardware.

## 3. Interfaces
`bsp::inject::Inject` (existing type):

| Method | Returns | Requirement |
|--------|---------|-------------|
| `keypress(key: u8)` | `bool`, accepted | 001, 003, 004 |
| `ptt_button_press()` / `ptt_button_release()` | | 010, 011 |
| `ai_button_press()` / `ai_button_release()` | | 012 |
| `set_battery_percentage(p: u8)` | | 020 |
| `init()` | | 030 |

State is held in `static` atomics: no heap and no `unsafe` (CLAUDE.md rules 3 and 4). Tests run with
`--test-threads=1`, so one test's injected state never interleaves with another's.

## 4. Errors and timing
Injection is synchronous. A key or button state is visible to the very next driver read.

## 5. Open questions
- Should injected keys bypass `KeyboardTask`'s PTT-as-keyboard mock (`button_moch_keyboard`),
  which turns a PTT press into key `A`? This spec leaves that task code unchanged.
- Does the USB slice of #164 need a larger key queue, for scripted typing at full speed?
