# Historical WWO globe icon

The historical project icon is the existing WWO-Sphere.ico (73,613 bytes; SHA-256
61025e662c22f84bb07a2ac1232621c8d69227a6d60b7abe00ceae8e0be9e6bf; 16–256px, ten images).
Previous local desktop shortcuts used it externally. The portable game now reads the same icon
from Windows PE resource group 101; no separate file is needed to launch the built game.

For a Windows build, set WWO_ICON_FILE to an authorized copy of this icon, or provide the
authorized asset at assets/icons/WWO-Sphere.ico. The build verifies the exact SHA-256 of the
staged icon and embeds all sizes alongside VERSIONINFO using the existing Windows SDK
resource compiler. The main window/taskbar and startup splash use resource group 101.
A Windows numbered release must include this icon. An unnumbered compile/validation without
an icon remains possible for public-source CI; it is not a branded release. Explicitly
supplying a missing or different icon is an error.

The local copy used for internal testing is not included in this public-source change.
This is no claim of third-party public redistribution permission; a remote numbered build
must have an independently authorized input, or stop. Do not upload private/local graphics
just to make CI pass. No development-computer path is stored in the executable or source.
