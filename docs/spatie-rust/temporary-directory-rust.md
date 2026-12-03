# temporary-directory-rust

- Source URL: https://spatie.be/docs/temporary-directory-rust
- Retrieval date: 2026-12-03
- Version: version not stated
- Fetch tool: PowerShell Invoke-WebRequest (TinyFish unavailable); HTML content converted to Markdown

---

## 

Source: https://spatie.be/docs/temporary-directory-rust/v1/introduction

This package allows you to quickly create, use and delete a temporary directory in the system's temporary directory.

Here's a quick example on how to create a temporary directory and delete it:

```
use spatie_temporary_directory::TemporaryDirectory;

let temporary_directory = TemporaryDirectory::new().create()?;

// Get a path inside the temporary directory
temporary_directory.path_for("temporaryfile.txt")?;

// Delete the temporary directory and all the files inside it
temporary_directory.delete()?;
```

You can also have the directory [deleted automatically](usage#deleting-a-temporary-directory-when-the-object-is-destroyed) when the object goes out of scope. Automatic cleanup is off by default.

---

## 

Source: https://spatie.be/docs/temporary-directory-rust/v1/support-us

We invest a lot of resources into creating [open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our packages you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

---

## 

Source: https://spatie.be/docs/temporary-directory-rust/v1/installation-and-setup

You can install the package via Cargo. Add the crate to your application's `Cargo.toml`:

```
[dependencies]
spatie-temporary-directory = "1"
```

Requires Rust 1.89 or newer. You can install Rust with [rustup](https://rustup.rs/). No PHP runtime or external programs are required.

---

## 

Source: https://spatie.be/docs/temporary-directory-rust/v1/usage

### Creating a temporary directory

To create a temporary directory simply call the `create` method on a `TemporaryDirectory` object.

```
use spatie_temporary_directory::TemporaryDirectory;

let temporary_directory = TemporaryDirectory::new().create()?;
```

Alternatively, use the static `make` method on a `TemporaryDirectory` object.

```
use spatie_temporary_directory::TemporaryDirectory;

let temporary_directory = TemporaryDirectory::make()?;
```

By default, the temporary directory will be created in your system's temporary directory (usually `/tmp`), with an automatically generated name.

### Naming your temporary directory

If you want to use a custom name for your temporary directory instead of the generated name call the `name` method with a string `name` argument before the `create` method.

```
use spatie_temporary_directory::TemporaryDirectory;

let temporary_directory = TemporaryDirectory::new()
    .name(name)?
    .create()?;
```

By default an error will be returned if a directory already exists with the given argument. You can override this behaviour by calling the `force` method in combination with the `name` method.

```
use spatie_temporary_directory::TemporaryDirectory;

let temporary_directory = TemporaryDirectory::new()
    .name(name)?
    .force()
    .create()?;
```

This deletes the existing entry and all of its contents, so use only a trusted parent and name. Names are trimmed; reserved characters, `.` and `..` are rejected.

### Setting a custom location for a temporary directory

You can set a custom location in which your temporary directory will be created by calling the `location` method with a `location` argument.

```
use spatie_temporary_directory::TemporaryDirectory;

let temporary_directory = TemporaryDirectory::new()
    .location(location)
    .create()?;
```

`TemporaryDirectory::make()` creates a directory in the system's temporary directory. Use `location()` to choose a different parent.

### Setting custom permissions for a temporary directory

By default, the temporary directory will be created with permissions `0o777`, filtered by the process's umask on Unix. You can customize these permissions by calling the `permission` method with an integer `permission` argument before the `create` method.

```
use spatie_temporary_directory::TemporaryDirectory;

let temporary_directory = TemporaryDirectory::new()
    .permission(0o755)
    .create()?;
```

### Determining paths within the temporary directory

You can use the `path_for` method to determine the full path to a file or directory in the temporary directory:

```
use spatie_temporary_directory::TemporaryDirectory;

let temporary_directory = TemporaryDirectory::new().create()?;
temporary_directory.path_for("dumps/datadump.dat")?;
```

`path()` returns the root. `path_for()` creates parent directories and returns a `PathBuf`. Child paths containing a dot are treated as filenames; paths without dots are directories. See [path handling details](#path-handling-details) for extensionless files and directories with dots in their names.

### Emptying a temporary directory

Use the `empty` method to delete all the files inside the temporary directory.

```
temporary_directory.empty()?;
```

### Deleting a temporary directory

Once you're done processing your temporary data you can delete the entire temporary directory using the `delete` method. All files inside of it will be deleted.

```
temporary_directory.delete()?;
```

### Deleting a temporary directory when the object is destroyed

If you want to automatically have the filesystem directory deleted when the object instance goes out of scope, you can enable `delete_when_destroyed(true)` on the `TemporaryDirectory` object.

```
use spatie_temporary_directory::{Error, TemporaryDirectory};

fn handle_temporary_files() -> Result {
    let temporary_directory = TemporaryDirectory::new()
        .delete_when_destroyed(true)
        .create()?;

    // ... use the temporary directory

    Ok(()) // No need to manually call temporary_directory.delete()!
}

handle_temporary_files()?;
```

You can also call `drop(temporary_directory)`. Automatic cleanup is off by default; pass `false` to disable it. Drop cannot return errors, so use explicit `delete()` when a cleanup failure must be handled. Process termination and `mem::forget` can bypass Drop; it is not secret erasure.

### Directory lifecycle details

`new()` configures the object; `create()` performs filesystem I/O and consumes the configuration, returning the created directory. `make()` is shorthand for `new().create()` and does not enable automatic cleanup. Keep the returned object alive while its files are needed. Keeping a `PathBuf` alone does not keep the directory alive.

Configure name and location before creation. Missing parents are created but are not owned or removed by the package. An empty location selects `std::env::temp_dir()`; prefer an absolute parent if your application may change its working directory. Changing `name` or `location` after creation changes explicit operations' paths without moving files. Drop still targets the last successfully created path. Create another object for another directory.

`empty()` requires creation first, recreates the root and returns `&Self` for chaining. It is destructive and not atomic: recreation can fail after the old contents are gone. `delete()` does not consume the object and succeeds for an absent directory. It removes symlinks, including broken ones, without following their targets. Close open files before deletion, especially on Windows. An object configured with a name can explicitly delete that path without `create()`; only delete paths you own. Automatic cleanup only removes a path this object successfully created.

Use `exists()` to check whether the configured path exists and `get_name()` to get its name.

### Path handling details

`path_for` strips leading and trailing `/`, rejects parent components and existing symlink components, and checks dots in the child path only. A dot in the parent location does not change whether a child is treated as a file. For an extensionless file or a dotted directory, use `path().join(...)` and the standard filesystem API:

```
std::fs::write(temporary_directory.path().join("LICENSE"), "extensionless file")?;
std::fs::create_dir_all(temporary_directory.path().join("cache.v2"))?;
```

A plain `PathBuf::join` does not validate containment. Only join trusted relative paths; do not use it to bypass a rejected `path_for` call. Child-path checks do not protect against another process changing paths between checks and use.

### Handling errors

Methods that can fail return `spatie_temporary_directory::Error`. Use `?` to propagate the error, or match a variant when your application can recover.

| Error | Meaning | What to do |
| --- | --- | --- |
| `InvalidDirectoryName` | The name contains reserved characters or is `.` or `..` | Choose a single safe name, not a path |
| `PathAlreadyExists` | Another entry already occupies the requested path | Use a generated name, or explicitly opt into destructive `.force()` |
| `InvalidChildPath` | A child escapes the root or contains an existing symlink | Reject the input; do not bypass validation |
| `NotCreated` | `path_for` or `empty` ran before `create` | Create the directory first |
| `Io` | An operating system operation failed | Inspect the wrapped `std::io::Error`, including its `kind()` |

### Security and platform limits

- Use a parent controlled by your application. Path checks cannot stop another process replacing ancestors or symlinks between validation and use.

- Generated names avoid ordinary collisions but are not cryptographically unpredictable.

- `.force()` removes existing files, directories or symlinks without checking ownership. Never combine it with untrusted names or locations.

- Use `0o700` for private directories on Unix, subject to umask. The configured mode also applies to new child directories and the root recreated by `empty()`, not existing parents. Windows inherits ACLs instead.

- Recursive deletion removes entries, not file contents from storage. It is not secure erasure.

- Drop is best-effort cleanup, not a guarantee across crashes, aborts or process termination. Read bytes or move output elsewhere before dropping the owner.

---

## 

Source: https://spatie.be/docs/temporary-directory-rust/v1/testing

You can run the tests with Cargo:

```
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
cargo doc --locked --no-deps --all-features
cargo package --locked
```

CI runs these tests on Linux, macOS and Windows. It also checks Rust 1.89, rustfmt, Clippy and rustdoc. Unix-only tests check permissions and symlink behavior.

Set `RUSTFLAGS` and `RUSTDOCFLAGS` to `-D warnings` to match CI. Check the minimum supported Rust version with `cargo +1.89.0 test --locked --all-targets --all-features` and `cargo +1.89.0 test --locked --doc --all-features`.

Install `cargo-audit` with `cargo install cargo-audit --locked`, then run `cargo audit`. CI checks security advisories on Linux.

---

## 

Source: https://spatie.be/docs/temporary-directory-rust/v1/changelog

Please see [CHANGELOG](https://github.com/spatie/temporary-directory-rust/blob/main/CHANGELOG.md) for more information on what has changed recently.

---
