#!/bin/bash
set -euo pipefail

APP_NAME="CleanX"
BUNDLE_ID="com.opensource.cleanx"
SIGN_IDENTITY="${SIGN_IDENTITY:-}"
NOTARY_PROFILE="${NOTARY_PROFILE:-AC_PASSWORD}"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
BUILD_DIR="${ROOT_DIR}/build"

cd "${ROOT_DIR}"

VERSION="$("${ROOT_DIR}/scripts/version.sh")"
"${ROOT_DIR}/scripts/configure-version.sh"
export CLEANX_BUILD_VERSION="${VERSION}"
echo "CleanX ${VERSION}"

echo "1/6 编译 Rust 通用二进制 (arm64 + x86_64)..."
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin --bin cleanx
cargo build --release --target x86_64-apple-darwin --bin cleanx
mkdir -p "${BUILD_DIR}/universal"
lipo -create \
  target/aarch64-apple-darwin/release/cleanx \
  target/x86_64-apple-darwin/release/cleanx \
  -output "${BUILD_DIR}/universal/cleanx"

echo "2/6 构建 SwiftUI App..."
rm -rf "${BUILD_DIR}/${APP_NAME}.xcarchive"
xcodebuild -project macos-app/${APP_NAME}.xcodeproj \
  -scheme "${APP_NAME}" \
  -configuration Release \
  MARKETING_VERSION="${VERSION}" \
  CURRENT_PROJECT_VERSION="$(git rev-list --count HEAD)" \
  -archivePath "${BUILD_DIR}/${APP_NAME}.xcarchive" \
  archive

APP_PATH="${BUILD_DIR}/${APP_NAME}.xcarchive/Products/Applications/${APP_NAME}.app"
cp "${BUILD_DIR}/universal/cleanx" "${APP_PATH}/Contents/MacOS/cleanx-cli"

echo "3/6 对内置 Rust 二进制与主程序签名..."
if [ -n "${SIGN_IDENTITY}" ]; then
  codesign --force --options runtime --timestamp \
    --sign "${SIGN_IDENTITY}" \
    "${APP_PATH}/Contents/MacOS/cleanx-cli"
  codesign --force --deep --options runtime --timestamp \
    --entitlements macos-app/${APP_NAME}.entitlements \
    --sign "${SIGN_IDENTITY}" \
    "${APP_PATH}"
fi

echo "4/6 打包 DMG..."
DMG_PATH="${BUILD_DIR}/${APP_NAME}-${VERSION}-Universal.dmg"
rm -f "${DMG_PATH}"
hdiutil create -volname "${APP_NAME}" \
  -srcfolder "${APP_PATH}" \
  -ov -format UDZO "${DMG_PATH}"

echo "5/6 提交苹果公证..."
if [ -n "${SIGN_IDENTITY}" ]; then
  codesign --force --sign "${SIGN_IDENTITY}" "${DMG_PATH}"
  xcrun notarytool submit "${DMG_PATH}" \
    --keychain-profile "${NOTARY_PROFILE}" \
    --wait

  echo "6/6 装订公证票据..."
  xcrun stapler staple "${DMG_PATH}"
else
  echo "6/6 未设置 SIGN_IDENTITY，跳过签名与公证。"
fi

echo "发布包已就绪: ${DMG_PATH}"

DMG_SHA=$(shasum -a 256 "${DMG_PATH}" | awk '{print $1}')
printf 'SHA-256: %s\n' "${DMG_SHA}" | tee "${BUILD_DIR}/checksum.txt"

if [ -n "${SIGN_IDENTITY}" ]; then
  printf 'Signature: Apple Developer ID, notarized with Apple\n' >> "${BUILD_DIR}/checksum.txt"
else
  printf 'Signature: unsigned (no Apple Developer ID configured)\n' >> "${BUILD_DIR}/checksum.txt"
fi
printf '%s\n' "${DMG_PATH}" > "${BUILD_DIR}/dmg-path.txt"
