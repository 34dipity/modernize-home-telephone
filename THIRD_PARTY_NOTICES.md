# Third-party materials

## Project source

Authored project source and documentation use `MIT OR Apache-2.0` under the root license files.
The root licenses grant no rights to manufacturer manuals, product trademarks, dependencies, operating system packages, or bundled recordings.
Grandstream, HT813, au, Raspberry Pi, Asterisk, and other product names identify their respective products.
The project claims no manufacturer affiliation or certified interoperability.

## Manufacturer documentation

The [source manifest](.agents/skills/grandstream-ht813/references/sources.json) records publisher URLs, retrieval dates, editions, sizes, and checksums.
The authored skill and operational references remain in the public source distribution.
Preserved publisher originals remain local and are absent from public source archives, container build contexts, and maintained package source inventories.

The HT813 Administration Guide's copyright page requires Grandstream's written permission for reproduction.
The [publisher's PDF](https://www.grandstream.com/hubfs/Product_Documentation/HT813_Administration_Guide.pdf) retains the governing notice.
Possession of a downloaded manual establishes no project license for redistribution.
Keep original notices and bytes in a private archive.
The [publication guide](docs/publication.md) explains why the existing local Git history must remain private.

## Runtime and development dependencies

`Cargo.lock`, `web/pnpm-lock.yaml`, and `console/pnpm-lock.yaml` identify the resolved Rust and JavaScript dependency versions.
Dependency licenses remain in effect.
The console's exported icons include the [Lucide and Feather notices](console/static/licenses/lucide.txt) and [Simple Design System license](console/static/licenses/simple-design-system.txt).
The console supplies original Japanese explanations and parameter facts.
The runtime images also contain Debian packages under their package-specific terms.
The optional Public Phonebook sync downloads directory data at run time, and each record keeps its source's reuse terms.
The project distributes no directory data.

The gateway builds [Rusterisk](https://github.com/34dipity/Rusterisk) from the digest-pinned source in `deploy/rusterisk/Dockerfile`.
The archive at `gateway-source/rusterisk.tar.gz` is the unchanged source of the build.
The image includes both Rusterisk licenses.
The archive retains the upstream source notices.
Generated lab tones come from the project's waveform generator.

Source publication doesn't establish license completeness for a future binary or container release.
Review the exact distributed dependency artifacts and corresponding-source obligations before publishing compiled packages.
