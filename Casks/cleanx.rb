cask "cleanx" do
  version "0.9.0"
  sha256 :no_check

  url "https://github.com/opensource/cleanx/releases/download/v#{version}/CleanX-Universal.dmg"
  name "CleanX"
  desc "Open-source developer cache cleaner with native MCP support"
  homepage "https://github.com/opensource/cleanx"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: :sonoma

  app "CleanX.app"
  binary "#{appdir}/CleanX.app/Contents/MacOS/cleanx-cli", target: "cleanx"

  zap trash: [
    "~/.cleanx",
    "~/Library/Caches/com.opensource.cleanx",
    "~/Library/Preferences/com.opensource.cleanx.plist",
    "~/Library/Saved Application State/com.opensource.cleanx.savedState",
  ]
end
