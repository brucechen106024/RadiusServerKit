# Tools
Root BAT files are the supported entrypoints. bootstrap.bat checks prerequisites, verify.bat executes Rust tests, build_release.bat builds Windows and optionally a verified Linux remote build (--all), package_source.bat packages source, package_product.bat packages compiled product. These wrappers call the shared Rust controller rather than replicate business logic.
