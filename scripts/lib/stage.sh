# Install immutable release under version plus timestamp; preserve prior release.
# Copies the release directory $1 of version $2 and sets `release`.
install_release(){
    release="$BASE/releases/$2-$(date +%Y%m%d%H%M%S)-$$"
    mkdir -p "$release"
    cp -a "$1/VERSION" "$1/bin" "$1/scripts" "$1/manifest.json" "$1/Cargo.lock" "$release/"
    chmod 755 "$release/bin/rsk-server" "$release/bin/rsk-helper"
    chown -R root:root "$release"
    chmod -R go-w "$release"
    find "$release" -type d -exec chmod 755 {} +; find "$release" -type f -exec chmod a+r {} +
}
