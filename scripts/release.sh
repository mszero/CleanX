#!/bin/bash
set -euo pipefail

APP_NAME="MacDevCleaner"
BUNDLE_ID="com.opensource.macdevcleaner"
SIGN_IDENTITY="${SIGN_IDENTITY:-}"
NOTARY_PROFILE="${NOTARY_PROFILE:-AC_PASSWORD}"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
BUILD_DIR="${ROOT_DIR}/build"

cd "${ROOT_DIR}"

echo "1/6 编译 Rust 通用二进制 (arm64 + x86_64)..."
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin --bin cleaner-cli
cargo build --release --target x86_64-apple-darwin --bin cleaner-cli
mkdir -p "${BUILD_DIR}/universal"
lipo -create \
  target/aarch64-apple-darwin/release/cleaner-cli \
  target/x86_64-apple-darwin/release/cleaner-cli \
  -output "${BUILD_DIR}/universal/cleaner-cli"

echo "2/6 构建 SwiftUI App..."
rm -rf "${BUILD_DIR}/${APP_NAME}.xcarchive"
xcodebuild -project macos-app/${APP_NAME}.xcodeproj \
  -scheme "${APP_NAME}" \
  -configuration Release \
  -archivePath "${BUILD_DIR}/${APP_NAME}.xcarchive" \
  archive

APP_PATH="${BUILD_DIR}/${APP_NAME}.xcarchive/Products/Applications/${APP_NAME}.app"
cp "${BUILD_DIR}/universal/cleaner-cli" "${APP_PATH}/Contents/MacOS/cleaner-cli"

echo "3/6 对内置 Rust 二进制与主程序签名..."
if [ -n "${SIGN_IDENTITY}" ]; then
  codesign --force --options runtime --timestamp \
    --sign "${SIGN_IDENTITY}" \
    "${APP_PATH}/Contents/MacOS/cleaner-cli"
  codesign --force --deep --options runtime --timestamp \
    --entitlements macos-app/${APP_NAME}.entitlements \
    --sign "${SIGN_IDENTITY}" \
    "${APP_PATH}"
fi

echo "4/6 打包 DMG..."
DMG_PATH="${BUILD_DIR}/${APP_NAME}-Universal.dmg"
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
