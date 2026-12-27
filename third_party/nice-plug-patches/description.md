# Report the latency set in `activate()` correctly in the VST3 and CLAP wrappers

*Draft, not sent. Written for nice-plug's main branch at `6a802754` (`crates/nice-plug` is the same there as in 0.4.2). The two patches are independent.*

Two small fixes for plugins whose latency depends on the process mode, or that restore a latency with their state. Both concern `ActivateContext::set_latency_samples()`.

## 1. VST3: `Plugin::activate()` receives the previous process mode

`setupProcessing()` builds the `BufferConfig` from `current_process_mode` before it parses `setup.processMode`. `setActive(true)` then passes that config to the plugin, which sees the mode the host is leaving.

To reproduce, with a plugin that reports 240 samples in `ProcessMode::Offline` and 0 otherwise, call `setupProcessing()`, `setActive(true)`, `getLatencySamples()` and `setActive(false)` for each mode in turn:

| `processMode` | expected | 0.4.2 |
|---|---|---|
| `kRealtime` | 0 | 0 |
| `kOffline` | 240 | 0 |
| `kRealtime` | 0 | 240 |

The patch parses the mode first and stores the config with it. Nothing else in `setupProcessing()` changes.

## 2. CLAP: a latency set in `activate()` requests a restart

`WrapperActivateContext` sends the latency when it is dropped, after `is_activated` was set. `Task::LatencyChanged` then takes the path meant for an active plugin: it calls `request_restart()` and tells the host about the latency only during the next activation. The host deactivates and activates the plugin once more, and a note that started in between is lost.

CLAP allows this without a restart (`clap/ext/latency.h`): "The latency is only allowed to change during plugin->activate", and `changed()` is marked `[main-thread & being-activated]`.

The patch gives a latency set in `activate()` its own path: the context calls `changed()` directly, still inside `clap_plugin::activate()`. It no longer goes through the task queue, where it would also be handled too late if the wrapper does not recognise the main thread (a host without the thread-check extension that created the plugin on another thread). A latency changed at any other time still requests a restart, as before.

To reproduce, open a plugin that reports a non-zero latency in its first `activate()`, in a host that implements the latency extension: 0.4.2 calls `request_restart()` once, the patched wrapper calls `changed()` once and never `request_restart()`.

## Not changed

The VST3 wrapper still calls `restartComponent(kLatencyChanged)` when the latency changes in `setActive(true)`. Some hosts read the latency before they activate the plugin (JUCE's does) and need that message.

## Testing

Both were tested in a plugin that uses nice-plug, with a VST3 and a CLAP test host: the tests fail with 0.4.2 and pass with the patches. The patches add no test to nice-plug, which has none for its wrappers. They have not been tried in a DAW.

The patches and this text were written with an AI assistant.
