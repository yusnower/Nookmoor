# Bundled fonts

The desktop app embeds these faces so the typography matches the legacy build
on machines that do not have them installed. Both families are licensed under
the SIL Open Font License 1.1; the license texts live next to the files.

| File | Family | Weight / style | Source |
| --- | --- | --- | --- |
| `Manrope-Regular.ttf` | Manrope | 400 | `@expo-google-fonts/manrope` 0.4.3 (upstream <https://github.com/googlefonts/manrope>) |
| `Manrope-Medium.ttf` | Manrope | 500 | same |
| `Manrope-SemiBold.ttf` | Manrope | 600 | same |
| `Manrope-Bold.ttf` | Manrope | 700 | same |
| `Manrope-ExtraBold.ttf` | Manrope | 800 | same |
| `InstrumentSerif-Regular.ttf` | Instrument Serif | 400 | <https://github.com/google/fonts/tree/main/ofl/instrumentserif> |
| `InstrumentSerif-Italic.ttf` | Instrument Serif | 400 italic | same |

Files are unmodified. Manrope ships as a variable font upstream; the static
instances are embedded because the platform text system selects a face by
family plus weight trait.

`OFL-Manrope.txt` and `OFL-InstrumentSerif.txt` are the license texts for the
two families.
