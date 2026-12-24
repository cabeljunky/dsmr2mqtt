# Meters and versions

Which smart meters dsmr2mqtt reads, where they are, and how well that is tested. See [configuration](configuration.md#serial-device)
for the serial port, and [topics](topics.md) for what is published.

## Versions

| Standard | Year | Country | Line | Telegram | dsmr2mqtt |
| --- | --- | --- | --- | --- | --- |
| DSMR 2.2 | 2008 | the Netherlands | 9600 baud 7E1 | every 10 s; no CRC, no time; gas on the line after its header | yes (ADR-18) |
| DSMR 3.0 | 2010 | the Netherlands | 9600 baud 7E1 | every 10 s; no CRC, no time; gas as a "profile generic" object | yes (ADR-18) |
| DSMR 4.0, 4.0.4, 4.0.5, 4.0.7 | 2011 to 2014 | the Netherlands | 115200 baud 8N1 | every 10 s; CRC16, time | yes |
| DSMR 4.2, 4.2.2 | 2014 | the Netherlands | 115200 baud 8N1 | every 10 s | yes |
| DSMR 5.0, 5.0.2 | 2014 to 2016 | the Netherlands; the current P1 standard | 115200 baud 8N1 | every second | yes |
| DSMR 6.0 (X1), draft | 2025 | the Netherlands | 115200 baud 8N1 | its P1 telegram is that of DSMR 5.0.2 | the P1 telegram: should work, not tested; the new X1 interface: no |
| e-MUCS P1 1.x (Fluvius) | from 2019 | Belgium | 115200 baud 8N1 | every second; DSMR 5 plus peak demand, month peaks, water | yes |
| e-MUCS P1 2.1 (Fluvius) | 2025 | Belgium | 115200 baud 8N1 | DSMR 5.0.2 based | should work; no recorded telegram, not tested |
| Smarty (Creos) | from 2018 | Luxembourg | 115200 baud 8N1 | DSMR 4.2 based, **encrypted** (AES-128-GCM) | **no**: dsmr2mqtt cannot decrypt; a decrypted telegram is read |
| HAN P1 | from 2021 | Sweden | 115200 baud 8N1 | DSMR 5 based, with reactive power | yes |
| — | | Austria, Norway, Denmark, Switzerland | M-Bus or HAN | DLMS/COSEM, binary, mostly encrypted | no: not DSMR |

The version a meter has is in its telegram: `1-3:0.2.8(50)` is DSMR 5.0, `(42)` 4.2, `(40)` 4.0; DSMR 2 and 3 send none.
Belgian meters send their e-MUCS version in `0-0:96.1.4`. `/status` and the topic `dsmr/meter-stats/dsmr_version` show it.

## The serial line

The program starts at 115200 baud 8N1. With no valid telegram for 15 seconds it switches to 9600 baud 7E1, and back, until
telegrams come; the log says which. Nothing has to be set.

At 9600 baud it also clears the 8th bit of every byte. Some USB cables do not do 7 data bits, and stay at 8 without saying so;
the parity bit then arrives as the 8th bit. Telegrams are plain ASCII, so clearing it gives the text back. Parity errors are not
checked; DSMR 2 and 3 telegrams have no CRC either, so a corrupted value of such a meter is not noticed (ADR-2, ADR-18).

## Meters in the tests

| Meter | Standard | File |
| --- | --- | --- |
| Kamstrup (written for this repository) | DSMR 2.2 | `tests/data/p1-example-2.2.txt` |
| Iskra MT382 | DSMR 3.0, 4.0, 5.0 | `tests/data/p1-example-*.txt`, `tests/data/dsmr-reader/iskra*.txt` |
| Kaifa | DSMR 4.2, 5.0 | `tests/data/dsmr-reader/kaifa_*.txt` |
| Landis+Gyr E350 | DSMR 4.0, 4.2 | `tests/data/dsmr-reader/landisgyr350_*.txt` |
| Fluvius meters | e-MUCS 1.x | `tests/data/dsmr-reader/fluvius*.txt` (gas, water, several M-Bus devices, peaks, three phases) |
| Sagemcom T210-D (Smarty), decrypted | Luxembourg | `tests/data/dsmr-reader/luxembourg_smarty.txt` |
| Kamstrup | Sweden | `tests/data/dsmr-reader/sweden_kamstrup.txt` |

Every one parses completely, without an unknown object (`tests/dsmr_reader.rs`, `tests/telegrams.rs`). The switch to 7E1 and the
dropped parity bit are tested on a pseudo-terminal (`src/source.rs`): a DSMR 3 telegram with its parity bits in the 8th bit is read
as the original.

Not tested: a real P1 port of any meter, a USB cable at 7E1, a Belgian e-MUCS 2.1 meter, and a DSMR 6 meter.

## Sources

- Netbeheer Nederland: [X1 Companion Standard 6.0.0](https://www.netbeheernederland.nl/sites/default/files/2025-12/dsmr_6.0.0_x1_companion_standard.pdf)
  (December 2025), which keeps the P1 telegram of DSMR 5.0.2.
- Fluvius: [eMUCS-P1 1.7](https://www.fluvius.be/sites/fluvius/files/2025-09/smart-metering-system-emucs-p1-v1-7.pdf) and
  [eMUCS-P1 2.1](https://partner.fluvius.be/sites/fluvius/files/2025-09/digital-metering-system-emucs-p1-v2-1.pdf).
- Luxembourg: the key for the Smarty P1 port comes from the grid operator (Creos); the encryption is DLMS security suite 0,
  AES-128-GCM.
