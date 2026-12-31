# Microsoft Store

The Store offers the same program as an MSIX package. Microsoft signs it, so SmartScreen does not warn
about this copy. The files on GitHub stay unsigned. It is online at <https://apps.microsoft.com/detail/9nb2tr1grh5s>.

## Once

1. Reserve the name in [Partner Center](https://partner.microsoft.com/dashboard/apps-and-games/overview):
   **New product → MSIX or PWA app**.
2. Copy the values from **Product management → Product identity** into `config/store-identity.json`. They
   are public, every installed package contains them:

   ```json
   {
     "name": "<Package/Identity/Name>",
     "publisher": "<Package/Identity/Publisher>",
     "publisherDisplayName": "<Package/Properties/PublisherDisplayName>"
   }
   ```

Without this file, or for a preview, the package is called `shotlet-store-test.msix` and the Store refuses it.

## Every version

1. The **Release build** workflow builds and tries the package. Check the run for a warning about it, then
   `gh run download <run id> --name shotlet-store-v<version> --dir target/ci-store`.
2. In Partner Center, open the product, start a submission or an update, and upload `shotlet-store.msix`
   under **Packages**. Do not sign it.
3. After the certification the Store updates installed copies by itself.

Locally: `cargo build --locked --release -p shotlet`, then `cargo xtask windows-store`. Before the first
submission, install the package on a test system and run the Windows App Certification Kit.

The Store wants a first version number above 0, so 0.1.7 is 1.1.7.0 there. The app shows 0.1.7.

## What is different in this copy

- The Store updates it. It never asks GitHub for a new version.
- Settings and library are in `%LOCALAPPDATA%\Packages\<package>\LocalState`, apart from those of the other
  downloads. Windows deletes them when the app is uninstalled; saved pictures stay.
- **Start with the system** is a startup task of Windows. If it was switched off there, only the user can
  switch it on again.
- `shotlet` works in a terminal through an alias.

## Answers for the submission

- **Why runFullTrust:** Shotlet is a native Win32 desktop app. It needs full trust for global shortcuts, the
  tray icon, capturing the screen and windows, scrolling capture in other programs, and saving to folders
  that the user chooses. It never asks for administrator rights.
- **Why graphicsCaptureWithoutBorder:** Windows would otherwise draw a yellow line into recordings. Capturing starts only
  when the user asks for it.
- **Privacy policy:** `https://shotlet.net/guide/privacy`
- **Website and support:** `https://shotlet.net`, `https://github.com/lejylabs/shotlet/issues`
