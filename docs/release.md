# Building the app and signing it

wardenfill runs as a bare binary from a terminal, or as `wardenfill.app`,
which can start at login and gets its own Accessibility permission.

## Install or update the app (any Mac)

```sh
scripts/install-app.sh
```

This builds the app, signs it, puts it in `/Applications` and opens it. Run it
again to update. The first time, it makes a signing certificate for this Mac in
your login keychain (`scripts/signing-cert.sh`), and macOS may ask whether
`codesign` can use its key: enter your Mac password and choose **Always
Allow**. `scripts/bundle-app.sh` alone only builds `target/release/wardenfill.app`.

To start it at login, turn on **Start at login** in the menu, or run:

```sh
/Applications/wardenfill.app/Contents/MacOS/wardenfill login-item on
```

macOS may ask you to approve it in System Settings > General > Login
Items.

The first time the app runs it needs its own permission to read the focused
field and to type. Where that is depends on macOS:

- **macOS 27.3 and later:** System Settings > Privacy & Security > **System &
  App Protection Override**. Add wardenfill with **+** and choose **Override
  System Protections**. Access to chosen apps only (**Choose Apps**) isn't
  enough: with Orion allowed that way, macOS still kept wardenfill out of
  Orion's web pages. The full permission lets wardenfill read and control every
  app, as the Accessibility switch did before.
- **Before 27.3:** System Settings > Privacy & Security > **Accessibility**. If
  the app isn't in the list, drag it there from Finder.

Then quit and reopen wardenfill and the browser. macOS also asks once whether
wardenfill may send notifications. Allow them: that is how it tells you why it
filled nothing.

macOS ties the permission to the app's signature. An app signed with the same
certificate should keep it from one build to the next. Without a certificate
`scripts/bundle-app.sh` signs ad hoc, and the permission is lost with each
build, although it can still look granted. In that case clear the old entry,
open the app and give the permission again:

```sh
tccutil reset Accessibility org.wardenfill.app
```

The certificate is self-made. It works only for this: other Macs don't trust it,
and it doesn't help with Gatekeeper. Any program that you run can sign with it
through `codesign`, so it is no protection against a program that already runs
under your account.

The icon is `packaging/AppIcon.icns`. To change it, edit `packaging/icon.swift`,
run `swift packaging/icon.swift` and commit both files.

## Sign with a Developer ID (needs an Apple developer account)

1. In your Apple developer account, create a **Developer ID Application**
   certificate and install it in your login keychain. `security
   find-identity -v -p codesigning` lists it.
2. Pick a bundle id under a domain you control and keep it the same from
   one build to the next.
3. Build and sign:

   ```sh
   WARDENFILL_BUNDLE_ID=com.example.wardenfill \
   CODESIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
   scripts/bundle-app.sh
   ```

## Notarize (only if you share the app)

```sh
xcrun notarytool store-credentials wardenfill-notary   # once: Apple ID, team, app-specific password
ditto -c -k --keepParent target/release/wardenfill.app wardenfill.zip
xcrun notarytool submit wardenfill.zip --keychain-profile wardenfill-notary --wait
xcrun stapler staple target/release/wardenfill.app
```

## Before a release

The pull request that raises `VERSION` makes the release when it is merged (see
the README, "Releases"). The checks that need a Mac with a desktop don't run on
pull requests, so do them before you merge it:

- Once there is a runner with a desktop (docs/self-hosted-runners.md), start
  **Mac browsers** by hand on that branch and wait until it is green.
- Until then, run the commands in the README, "What CI doesn't check on the
  Mac", on a Mac.

## A Mac app in the release (not built yet)

Releases carry the source and the changelog. CI could also build the app for
Apple silicon and attach it. That needs:

1. **A job on the Mac runner** in `release.yml` that starts after `approved`. The
   release has to wait for it, and to fail if it was skipped: a skipped job
   counts as green.
2. **A clean build.** Pull request jobs can write to `CI_TARGET_CACHE` and to the
   runner's cargo folder, so the release needs a `CARGO_TARGET_DIR` and a
   `CARGO_HOME` of its own in `$RUNNER_TEMP`. The Rust toolchain belongs to the
   same user, so some trust in earlier jobs remains. Whoever builds this has to
   decide whether that is acceptable.
3. **`scripts/bundle-app.sh` has to respect `CARGO_TARGET_DIR`.** Today it reads
   `target/release`.
4. **The app as an archive** made with `ditto`, because an artifact doesn't keep
   the executable bit. The Mac job hands it over with `upload-artifact`, the
   release job takes it with `download-artifact`, both v3 (later versions refuse
   every server but GitHub), and attaches it once the tag exists.
5. **Checksums:** a `SHA256SUMS` file beside the archive.
6. **A word to the user.** The app would be signed ad hoc and not notarized, so
   macOS blocks the downloaded app until it is allowed in System Settings >
   Privacy & Security. The Accessibility permission has to be given again for
   each version. A Developer ID with notarizing (above) solves both.
