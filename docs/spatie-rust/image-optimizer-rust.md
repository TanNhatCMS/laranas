# image-optimizer-rust

- Source URL: https://spatie.be/docs/image-optimizer-rust
- Retrieval date: 2026-12-03
- Version: 1.0.3
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/introduction

This package can optimize PNGs, JPGs, WEBPs, AVIFs, SVGs and GIFs by running them through a chain of various [image optimization tools](which-tools-will-do-what). Here's how you can use it:

```
use spatie_image_optimizer::OptimizerChainFactory;

let optimizer_chain = OptimizerChainFactory::create();

optimizer_chain.optimize(path_to_image)?;
```

The image at `path_to_image` will be overwritten by an optimized version which should be smaller. The package will automatically decide which tools to use on a particular image.

Here are some [example conversions](example-conversions) that have been done by this package.

Install the [optimization tools](installation-and-setup#optimization-tools) first. See [usage](usage) to keep the original image or enable safe output.

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/support-us

We invest a lot of resources into creating [open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our packages you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/installation-and-setup

You can install the package via Cargo. Add the crate to your `Cargo.toml`:

```
[dependencies]
spatie-image-optimizer = "1.0.3"
```

Requires Rust 1.89 or newer.

### Upgrading from 1.0.2

Optimizer failures retain an `Error` in `OptimizerStatus::Failed` instead of a string. Match the error variant to handle a particular failure, or call `to_string()` for display text. `OptimizerStatus` no longer implements `Clone`, `PartialEq` or `Eq`.

`get_optimizers()` returns an exact-size iterator of borrowed optimizers. Iterate it directly without `.iter()`, or use `.nth(index)` in place of slice indexing. Optimizer traits, binary configuration and custom error handlers keep their existing signatures.

### Optimization tools

The package uses these optimizers for matching image formats:

- [Jpegoptim](https://github.com/tjko/jpegoptim)

- [Optipng](https://optipng.sourceforge.net/)

- [Pngquant](https://pngquant.org/)

- [SVGO](https://github.com/svg/svgo)

- [Gifsicle](https://www.lcdf.org/gifsicle/)

- [cwebp](https://developers.google.com/speed/webp/docs/precompiled)

- [avifdec and avifenc](https://github.com/AOMediaCodec/libavif)

Here's how to install all the optimizers on Ubuntu/Debian:

```
sudo apt-get install jpegoptim optipng pngquant gifsicle webp libavif-bin
npm install -g svgo@3
```

And here's how to install the binaries on MacOS (using [Homebrew](https://brew.sh/)):

```
brew install jpegoptim optipng pngquant gifsicle webp libavif
npm install -g svgo@3
```

And here's how to install the binaries on Fedora/RHEL/CentOS:

```
sudo dnf install jpegoptim optipng pngquant gifsicle libwebp-tools libavif-tools
npm install -g svgo@3
```

AVIF needs both `avifdec` and `avifenc` from libavif 0.9.3 or newer. Node is required for SVGO, not the library itself. On Windows, install the native executables and add them to `PATH`, or set their directory with `set_binary_path`. Missing binaries are optimizer failures, not silent skips. Installed tool versions affect supported flags and encoded output.

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/which-tools-will-do-what

The package will automatically decide which tools to use on a particular image.

### JPGs

JPGs will be made smaller by running them through [Jpegoptim](https://github.com/tjko/jpegoptim). These options are used:

- `-m85`: this will store the image with 85% quality. This setting [seems to satisfy Google's Pagespeed compression rules](https://webmasters.stackexchange.com/questions/102094/google-pagespeed-how-to-satisfy-the-new-image-compression-rules).

- `--force`: writes the result even if it is not smaller. See [safe output](usage#keeping-the-original-safe).

- `--strip-all`: this strips out all text information such as comments and EXIF data.

- `--all-progressive`: this will make sure the resulting image is a progressive one, meaning it can be downloaded using multiple passes of progressively higher details.

### PNGs

PNGs will be made smaller by running them through two tools. The first one is [Pngquant 2](https://pngquant.org/), a lossy PNG compressor. These options are used:

- `--quality=85`: sets the maximum quality to 85.

- `--force`: allows overwriting the output file.

After that we run the image through a second one: [Optipng](https://optipng.sourceforge.net/). These options are used:

- `-i0`: produces a non-interlaced image.

- `-o2`: this sets the optimization level to two (multiple IDAT compression trials).

- `-quiet`: suppresses normal progress output.

### SVGs

SVGs will be minified by [SVGO](https://github.com/svg/svgo) with its installed default configuration. To preserve IDs or a `viewBox`, pass `--config` and the path to your configuration using `Tool::Svgo.with_options`. Check the rendered image, especially when other elements reference its IDs.

Please be aware that SVGO can break your svg. You'll find more info on that in this [excellent blogpost](https://www.sarasoueidan.com/blog/svgo-tools/) by [Sara Soueidan](https://twitter.com/SaraSoueidan).

### GIFs

GIFs will be optimized by [Gifsicle](https://www.lcdf.org/gifsicle/). These options will be used:

- `-b`: writes the optimized image back to the input file.

- `-O3`: this sets the optimization level to Gifsicle's maximum, which produces the slowest but best results.

### WEBPs

WEBPs will be optimized by [Cwebp](https://developers.google.com/speed/webp/docs/cwebp). These options will be used:

- `-m 6` for the slowest compression method in order to get the best compression.

- `-pass 10` for maximizing the amount of analysis passes.

- `-mt` multithreading for some speed improvements.

- `-q 90` Quality factor that brings the least noticeable changes.

(Settings are originally taken from [here](https://medium.com/@vinhlh/how-i-apply-webp-for-optimizing-images-9b11068db349).)

### AVIFs

AVIFs will be optimized by [avifenc](https://github.com/AOMediaCodec/libavif/blob/main/doc/avifenc.1.md). These options will be used:

- `-a cq-level=23`: Constant Quality level. Lower values mean better quality and greater file size (0-63).

- `-j all`: Number of jobs (worker threads, `all` uses all available cores).

- `--min 0`: Min quantizer for color (0-63).

- `--max 63`: Max quantizer for color (0-63).

- `--minalpha 0`: Min quantizer for alpha (0-63).

- `--maxalpha 63`: Max quantizer for alpha (0-63).

- `-a end-usage=q` Rate control mode set to Constant Quality mode.

- `-a tune=ssim`: SSIM as tune the encoder for distortion metric.

(Settings are originally taken from [here](https://web.dev/compress-images-avif/#create-an-avif-image-with-default-settings) and [here](https://github.com/feat-agency/avif).)

AVIF also needs `avifdec`. It decodes into a temporary PNG using `-j all --ignore-icc --no-strict --png-compress 0`. Both processes share the optimizer's timeout budget and the PNG is removed on success or error. Set encoder options to `["-j", "1"]` when CPU resources are limited.

### Changing the quality

Use `OptimizerChainFactory::with_quality(q)?` with a quality from 0 through 100. It sets JPEG, PNG and WebP quality to `q`, and AVIF `cq-level` to `round(63 - q * 0.63)`.

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/usage

This is the default way to use the package:

```
use spatie_image_optimizer::OptimizerChainFactory;

let optimizer_chain = OptimizerChainFactory::create();

optimizer_chain.optimize(path_to_image)?;
```

- The chain checks the file contents and runs only tools that support its format.

- Matching tools overwrite the input. Output can grow or remain partial after a failure.

- Install the [optimization tools](installation-and-setup#optimization-tools) first. Missing binaries are logged failures, not skips.

- Enable `safe_output(true)` to publish only smaller, error-free output.

To keep the original image, you can pass through a second argument to `optimize_to`:

```
use spatie_image_optimizer::OptimizerChainFactory;

let optimizer_chain = OptimizerChainFactory::create();

optimizer_chain.optimize_to(path_to_image, path_to_output)?;
```

In that example the package won't touch `path_to_image` and write an optimized version to `path_to_output`.

For guarantees about replacing the original, see [keeping the original safe](#keeping-the-original-safe).

### Setting a timeout

Set each optimizer's time budget with `set_timeout(Duration)`:

```
use std::time::Duration;

optimizer_chain
    .set_timeout(Duration::from_secs(10))
    .optimize(path_to_image)?;
```

In this example each optimizer in the chain will get a maximum 10 seconds to do its job.

### Handling errors

By default, when an optimizer fails (for example its binary exits with a non-zero status), the failure is logged and the chain simply continues with the next optimizer. If you'd rather be notified, or abort the whole chain, use `throws`.

Call `throws(true)` to make the chain return the failure and stop:

```
optimizer_chain
    .throws(true)
    .optimize(path_to_image)?;
```

Pass `false` to keep the default "log and continue" behaviour explicitly:

```
optimizer_chain
    .throws(false)
    .optimize(path_to_image)?;
```

Or pass a closure to decide for yourself. The handler receives the error, the optimizer that failed and the image being optimized. Return `Ok(())` to continue with the next optimizer, or return `Err(...)` to abort the chain:

```
optimizer_chain
    .on_error(|exception, optimizer, image| {
        report(exception);

        // Return Ok(()) to continue the chain, or Err(...) to abort it.
        Ok(())
    })
    .optimize(path_to_image)?;
```

Any error raised while applying an optimizer, most notably a process timeout when an optimizer exceeds its [timeout](#setting-a-timeout), flows through this same mechanism. With the default (or `throws(false)`) it is caught and the chain continues; with `throws(true)` or a closure you get to inspect and decide what to do with it.

Validation and filesystem errors still return `Err`. Calling `throws` replaces a custom handler. A timeout returns `Error::Timeout`; `Error::Process` includes the exit code, stdout and stderr. Rust panics are not caught. `report` above is your application's error-reporting function.

### Creating your own optimization chains

If you want to customize the chain of optimizers you can do so by adding `Optimizer`s manually to an `OptimizerChain`.

Here's an example where we only want `jpegoptim` and `pngquant` to be used:

```
use spatie_image_optimizer::{OptimizerChain, Tool};

let optimizer_chain = OptimizerChain::new()
    .add_optimizer(Tool::Jpegoptim.with_options(["--strip-all", "--all-progressive"]))
    .add_optimizer(Tool::Pngquant.with_options(["--force"]));
```

Notice that you can pass the options an optimizer should use to `with_options`.

Inspect configured optimizers without exposing their storage:

```
use spatie_image_optimizer::{OptimizerChain, Tool};

let chain = OptimizerChain::new()
    .add_optimizer(Tool::Optipng.with_options(["-o2"]))
    .add_optimizer(Tool::Gifsicle.with_options(["-O3"]));

let names: Vec = chain.get_optimizers().map(|optimizer| optimizer.name()).collect();
assert_eq!(names, ["optipng", "gifsicle"]);
```

`set_optimizers(Vec<Box<dyn Optimizer>>)` replaces all entries, retaining their order. Boxing is only needed when supplying a collection of different optimizer types; `add_optimizer` accepts an optimizer directly.

### Writing custom optimizers

Implement `Optimizer` for a command-line tool or application-specific operation:

```
use spatie_image_optimizer::{Error, Image, Logger, Optimizer, OptimizerChain, run_command};
use std::process::Command;
use std::time::Duration;

struct StripJpegMetadata;

impl Optimizer for StripJpegMetadata {
    fn name(&self) -> &str {
        "strip-jpeg-metadata"
    }

    fn can_handle(&self, image: &Image) -> bool {
        image.mime().is_ok_and(|mime| mime == "image/jpeg")
    }

    fn optimize(&self, image: &Image, logger: &dyn Logger, timeout: Duration) -> Result {
        let mut command = Command::new("jpegoptim");
        command.arg("--strip-all").arg(std::path::absolute(image.path())?);
        run_command(&mut command, timeout, logger)
    }
}
OptimizerChain::new()
    .add_optimizer(StripJpegMetadata)
    .throws(true)
    .optimize(&source)?;
```

- Use the same trait for an optimizer that calls a service. Write the result to `image.path()` and set your client's timeout from the supplied duration.

- Return errors, not panics. [`throws`](#handling-errors) and `on_error` apply to custom optimizers too.

- Own scratch files with RAII so cleanup finishes before error callbacks run.

- Commands use literal arguments, not a shell. Pass `["-q", "85"]`, not `["-q 85"]`.

- `set_options` replaces arguments, `set_binary_path` selects their directory, `set_binary_name` overrides an executable and `set_decode_binary_name` overrides the AVIF decoder.

- Zero disables binary timeouts. A timed-out direct child is killed and reaped; independently spawned descendants are not.

### Keeping the original safe

Direct writes can leave partial or larger files. Use `safe_output(true)` for safer replacement; read the [examples and safety contract](safe-output-and-reports#keeping-the-original-safe). This is not a sandbox or an image-validity check.

### Reading optimization reports

Use `optimize_with_report` or `optimize_to_with_report` for sizes, timing and per-optimizer outcomes. See the [report example and field reference](safe-output-and-reports#reading-optimization-reports); check `report.status` before assuming a file was published.

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/logging-the-optimization-process

By default the package will not throw any optimizer errors and just operate silently. To verify what the package is doing you can set a logger:

```
use spatie_image_optimizer::OptimizerChainFactory;

let optimizer_chain = OptimizerChainFactory::create();

optimizer_chain
    .use_logger(MyLogger)
    .optimize(path_to_image)?;
```

A logger is a type that implements `Logger`. The package will write to log which optimizers are used, which commands are executed and their output. `MyLogger` above is your application's logger.

If your application uses [tracing](https://docs.rs/tracing), pass `TracingLogger` to send these messages to its subscriber:

```
use spatie_image_optimizer::{OptimizerChainFactory, TracingLogger};

let optimizer_chain = OptimizerChainFactory::create();

optimizer_chain
    .use_logger(TracingLogger)
    .optimize(path_to_image)?;
```

A closure receiving a `Level` and message also implements `Logger`. Failures include their error details whether the chain continues or aborts. Avoid confidential command arguments when collecting logs centrally. Validation and filesystem failures still return `Err` with the default policy.

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/example-conversions

Here are some real life example conversions done by this package.

Methodology for JPG, WEBP, AVIF images: the [original image](https://unsplash.com/photos/jTeQavJjBDs) has been fed to [spatie/image](https://github.com/spatie/image) (using the default GD driver) and resized to 2048px width.

These are the existing [PHP fixtures](https://github.com/spatie/image-optimizer#example-conversions), optimized with the Rust package's default chain without resizing again. The GIF is an additional Rust test fixture.

| Format | Original bytes | Optimized bytes | Reduction |
| --- | --- | --- | --- |
| JPG | 789,989 | 523,422 | 33.74% |
| WebP | 472,102 | 414,036 | 12.30% |
| AVIF | 742,683 | 197,712 | 73.38% |
| PNG | 40,302 | 9,764 | 75.77% |
| SVG | 25,586 | 19,164 | 25.10% |
| GIF | 652,193 | 609,977 | 6.47% |

Sizes are measured in bytes, not rounded kilobytes. These results were measured on Linux on November 23, 2026, with jpegoptim 1.4.7, pngquant 2.18.0, OptiPNG 0.7.8, SVGO 3.3.5, Gifsicle 1.96, cwebp 1.5.0 and libavif 1.2.1 with the AOM 3.12.1 encoder. Results will vary with tool versions and image content. A smaller file does not imply identical pixels; JPEG, PNG, WebP and AVIF optimization can be lossy. No DSSIM score was measured.

### jpg

Original, 789,989 bytes:

Optimized, 523,422 bytes (33.74% smaller):

### webp

Original, 472,102 bytes:

Optimized, 414,036 bytes (12.30% smaller):

### avif

Original, 742,683 bytes:

Optimized, 197,712 bytes (73.38% smaller):

Photo credit: Jeff Sheldon, via [Unsplash](https://unsplash.com).

### png

Original: Photoshop 'Save for web' | PNG-24 with transparency

40,302 bytes

Optimized, 9,764 bytes (75.77% smaller):

### svg

Original: Illustrator | Web optimized SVG export

25,586 bytes

Optimized, 19,164 bytes (25.10% smaller):

### gif

Original, 652,193 bytes:

Optimized, 609,977 bytes (6.47% smaller):

To try these conversions yourself, use the [default chain](usage) with the images in `tests/fixtures`. Use `optimize_to` to keep the source images untouched. The [native tests](testing) run every format and check the output.

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/changelog

Please see [CHANGELOG](https://github.com/spatie/image-optimizer-rust/blob/main/CHANGELOG.md) for more information on what has changed recently.

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/testing

```
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
cargo doc --locked --no-deps --all-features
cargo package --locked
```

To run the native conversions and documentation examples, install the [optimization tools](installation-and-setup#optimization-tools):

```
cargo test --locked --test native_tools -- --ignored --nocapture
cargo test --locked --test documentation -- --ignored
```

The [README testing section](https://github.com/spatie/image-optimizer-rust/blob/main/README.md#testing) describes example setup, native test coverage and CI checks.

Set `RUSTFLAGS` and `RUSTDOCFLAGS` to `-D warnings` to match CI. Check the minimum supported Rust version with `cargo +1.89.0 test --locked --all-targets --all-features` and `cargo +1.89.0 test --locked --doc --all-features`.

Install `cargo-audit` with `cargo install cargo-audit --locked`, then run `cargo audit`. CI checks security advisories on Linux.

---

## 

Source: https://spatie.be/docs/image-optimizer-rust/v1/safe-output-and-reports

Safe output optimizes a working copy and only publishes a smaller, error-free candidate. Reports expose sizes, timing and individual optimizer outcomes.

### Keeping the original safe

Enable `safe_output(true)` to optimize a working copy before replacing the destination:

```
use spatie_image_optimizer::{OptimizerChainFactory, OutputStatus};

let report = OptimizerChainFactory::create()
    .safe_output(true)
    .optimize_with_report(path_to_image)?;

match report.status {
    OutputStatus::Written => println!("Saved {} bytes", report.bytes_saved()),
    OutputStatus::KeptOriginal => println!("No size reduction; kept the original"),
    OutputStatus::Discarded => eprintln!("An optimizer failed; kept the original"),
}
```

To preserve the source and use a separate destination:

```
use spatie_image_optimizer::OptimizerChainFactory;

let report = OptimizerChainFactory::create()
    .safe_output(true)
    .throws(true)
    .optimize_to_with_report(path_to_image, path_to_output)?;
println!("{:?}: {} bytes saved", report.status, report.bytes_saved());
```

The working copy lives in a private temporary directory beside the destination. Use a trusted, writable parent directory with enough space for the copy and encoder scratch files. Destination symlinks and separate-output source aliases, including hard links, are rejected.

If the candidate is not smaller or no tools match, in-place optimization keeps the original and separate-output optimization writes a copy of the source. If any optimizer fails under a continuing error policy, the entire candidate is discarded and an existing destination stays untouched. Check `OutputStatus::Discarded`; `Ok` alone does not mean a file was published. Use `throws(true)` to abort on optimizer failures.

Publication uses a same-filesystem rename, atomic where supported. Existing destinations retain their `std::fs::Permissions`; new outputs copy the source permissions. Ownership, ACLs, extended attributes and timestamps may change. Other hard links and open handles still refer to the old file. There is no `fsync` or power-loss durability guarantee. Forced termination may leave scratch files behind.

Custom optimizers receive the working path. Supply explicit configuration paths when an encoder discovers configuration relative to its input. This is not a sandbox or an image-validity check. Keep encoders updated and isolate untrusted uploads at the operating-system level.

### Reading optimization reports

Use `optimize_with_report` or `optimize_to_with_report` with any chain, with or without safe output:

```
use spatie_image_optimizer::{OptimizerChainFactory, OptimizerStatus};

let report = OptimizerChainFactory::create()
    .safe_output(true)
    .optimize_with_report(path_to_image)?;

println!("Input: {} bytes; candidate: {:?}; elapsed: {:?}",
    report.original_bytes, report.candidate_bytes, report.elapsed);
for optimizer in &report.optimizers {
    match &optimizer.status {
        OptimizerStatus::Succeeded => println!("{}: completed in {:?}", optimizer.name, optimizer.elapsed),
        OptimizerStatus::Skipped => println!("{}: unsupported format", optimizer.name),
        OptimizerStatus::Failed(message) => eprintln!("{}: {message}", optimizer.name),
    }
}
```

`input` and `output` identify the requested paths. `original_bytes` is the input size before optimization. `candidate_bytes` is the working size before acceptance, not the final output size; it can be larger or `None` after a failure. `bytes_saved()` counts published reduction against the source and returns zero for growth, retained originals and discarded candidates.

- `optimizers` lists entries in execution order.

- `Skipped` means the optimizer does not handle that format. `Succeeded` does not guarantee smaller output.

- `Failed(Error)` retains the original error, including process output, exit status, timeout or IO source. Match it without parsing a message.

- Total `elapsed` includes preparation and publication. Per-tool times include support checks.

- Without safe output, `Written` can include larger or partial output after a continued error.

- Aborted chains return `Err`, not partial reports.

```
use spatie_image_optimizer::{Error, OptimizerChain, OptimizerStatus, Tool};

let report = OptimizerChain::new()
    .add_optimizer(Tool::Jpegoptim.with_options(["--strip-all"]).set_binary_name(missing_tool))
    .optimize_with_report(&source)?;

if let OptimizerStatus::Failed(Error::Io(error)) = &report.optimizers[0].status {
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}
```

---
