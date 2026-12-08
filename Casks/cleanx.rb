cask "cleanx" do
  version "0.9.1"
  sha256 :no_check

  url "https://github.com/mszero/CleanX/releases/download/v#{version}/CleanX-#{version}-Universal.dmg"
  name "CleanX"
  desc "Open-source developer cache cleaner with native MCP support"
  homepage "https://github.com/mszero/CleanX"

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
