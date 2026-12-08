cask "cleanx" do
  version "0.9.9"
  sha256 "3249d1f748747f8894c7c7a4e5c3c8dfe84d4f7ef3922211f7de448bb1c0e8b6"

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
