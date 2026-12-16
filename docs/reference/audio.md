# Audio (Media1 / Media2)

> Reference for implementing oxvif — not part of the crate. Shared types: [types.md](types.md).
> Audio operations are not a separate ONVIF service — they live in the Media1 (`trt`) and
> Media2 (`tr2`) WSDLs. This file is the README-style audio view across both.

- **WSDL:** https://www.onvif.org/ver10/media/wsdl/media.wsdl · https://www.onvif.org/ver20/media/wsdl/media.wsdl
- **ONVIF Profile:** S (input) / T (output, backchannel)
- **oxvif status:** ◐ source, output and decoder configurations covered on both services through
  `AudioConfigurations` (`audio_configurations`, bound to Media1 or Media2); the physical-output
  list, profile add/remove and the backchannel extras are unimplemented.

---

## Operations & oxvif coverage

### Sources / inputs (Media1)
| Operation | oxvif | method |
|-----------|:----:|--------|
| GetAudioSources | ✓ | `get_audio_sources` |
| GetAudioSourceConfigurations | ✓ | `get_audio_source_configurations` |
| GetAudioSourceConfiguration | ✓ | `AudioConfigurations::get` |
| GetCompatibleAudioSourceConfigurations | ✓ | `AudioConfigurations::list` with a profile token |
| SetAudioSourceConfiguration | ✓ | `AudioConfigurations::set` |
| GetAudioSourceConfigurationOptions | ✓ | `AudioConfigurations::options` |
| Add/RemoveAudioSourceConfiguration | — | — |

### Encoders (Media1)
| Operation | oxvif | method |
|-----------|:----:|--------|
| GetAudioEncoderConfigurations | ✓ | `get_audio_encoder_configurations` |
| GetAudioEncoderConfiguration | ✓ | `get_audio_encoder_configuration` |
| SetAudioEncoderConfiguration | ✓ | `set_audio_encoder_configuration` |
| GetAudioEncoderConfigurationOptions | ✓ | `get_audio_encoder_configuration_options` |
| Add/RemoveAudioEncoderConfiguration | — | — |

### Media2 audio
| Operation | oxvif | method |
|-----------|:----:|--------|
| GetAudioSourceConfigurations | ✓ | `get_audio_source_configurations_media2` |
| GetAudioEncoderConfigurations | ✓ | `get_audio_encoder_configurations_media2` |
| GetAudioEncoderConfigurationOptions | ✓ | `get_audio_encoder_configuration_options_media2` |
| SetAudioEncoderConfiguration | ✓ | `set_audio_encoder_configuration_media2` |
| GetAudioOutputConfigurations | ✓ | `get_audio_output_configurations_media2` |
| GetAudioDecoderConfigurations | ✓ | `get_audio_decoder_configurations_media2` |
| SetAudioSource/Output/DecoderConfiguration | ✓ | `AudioConfigurations::set` |
| GetAudio*ConfigurationOptions (source/output/decoder) | ✓ | `AudioConfigurations::options` |

A Media2-bound `AudioConfigurations::get` reads one configuration through the plural
`GetAudio*Configurations` with a `ConfigurationToken`.

### Outputs / decoders (Media1)
| Operation | oxvif | method |
|-----------|:----:|--------|
| GetAudioOutputConfigurations / GetAudioDecoderConfigurations | ✓ | `AudioConfigurations::list` |
| GetAudioOutputConfiguration / GetAudioDecoderConfiguration | ✓ | `AudioConfigurations::get` |
| GetCompatibleAudioOutputConfigurations / GetCompatibleAudioDecoderConfigurations | ✓ | `AudioConfigurations::list` with a profile token |
| SetAudioOutputConfiguration / SetAudioDecoderConfiguration | ✓ | `AudioConfigurations::set` |
| GetAudioOutputConfigurationOptions / GetAudioDecoderConfigurationOptions | ✓ | `AudioConfigurations::options` |
| Add/RemoveAudioOutputConfiguration, Add/RemoveAudioDecoderConfiguration | — | — |

### Unimplemented
`GetAudioOutputs` (Media1), plus Media2 audio clips / multicast decoder (see [media2.md](media2.md)).

---

## Field shapes

The audio config ops follow the **same family patterns** documented in [media1.md](media1.md)
(`Get/Set/Options/Add/Remove<Kind>Configuration`) and the Media2 shape in [media2.md](media2.md).
Concrete config types: `tt:AudioSourceConfiguration`, `tt:AudioEncoderConfiguration`
(`Encoding` ∈ G711/G726/AAC, `Bitrate`, `SampleRate`), `tt:AudioOutputConfiguration`,
`tt:AudioDecoderConfiguration` — see onvif.xsd.

_Source: media.wsdl + media2 wsdl (fetched 2026-05)._
