cask "mac-dev-cleaner" do
  version "0.1.0"
  sha256 :no_check

  url "https://github.com/opensource/mac-dev-cleaner/releases/download/v#{version}/MacDevCleaner-Universal.dmg"
  name "MacDevCleaner"
  desc "Open-source developer cache cleaner with native MCP support"
  homepage "https://github.com/opensource/mac-dev-cleaner"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: :sonoma

  app "MacDevCleaner.app"
  binary "#{appdir}/MacDevCleaner.app/Contents/MacOS/cleaner-cli", target: "cleaner-cli"

  zap trash: [
    "~/.mac-dev-cleaner",
    "~/Library/Caches/com.opensource.macdevcleaner",
    "~/Library/Preferences/com.opensource.macdevcleaner.plist",
    "~/Library/Saved Application State/com.opensource.macdevcleaner.savedState",
  ]
end
