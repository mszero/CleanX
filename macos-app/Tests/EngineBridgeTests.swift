import Darwin
import Foundation

@main
struct EngineBridgeTests {
    static func main() async throws {
        #if !DEBUG
        setenv("CLEANX_CLI", "/usr/bin/true", 1)
        precondition(EngineBridge.resolveBinary() == nil, "Release must use its bundled CLI")
        unsetenv("CLEANX_CLI")
        #endif
        let shell = URL(fileURLWithPath: "/bin/sh")
        let output = try await EngineBridge.run(
            binary: shell,
            arguments: ["-c", "dd if=/dev/zero bs=65536 count=4 >&2; printf ready"],
            timeout: .seconds(5)
        )
        precondition(String(decoding: output, as: UTF8.self) == "ready")

        do {
            _ = try await EngineBridge.run(
                binary: shell, arguments: ["-c", "exec /usr/bin/yes"],
                timeout: .seconds(5), stdoutLimit: 4096
            )
            preconditionFailure("Expected the output cap to stop the child")
        } catch EngineError.outputLimitExceeded {}

        do {
            _ = try await EngineBridge.run(
                binary: shell, arguments: ["-c", "exec /bin/sleep 30"],
                timeout: .milliseconds(100)
            )
            preconditionFailure("Expected the deadline to stop the child")
        } catch EngineError.timedOut {}

        let pidFile = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: pidFile) }
        let task = Task {
            try await EngineBridge.run(
                binary: shell,
                arguments: ["-c", "trap '' TERM; printf %s $$ > \"$1\"; exec /bin/sleep 30", "test", pidFile.path],
                timeout: .seconds(10)
            )
        }
        let startupDeadline = ContinuousClock.now + .seconds(5)
        var pid: pid_t?
        while pid == nil && ContinuousClock.now < startupDeadline {
            if let text = try? String(contentsOf: pidFile, encoding: .utf8) {
                pid = pid_t(text)
            }
            if pid == nil { try await Task.sleep(for: .milliseconds(20)) }
        }
        task.cancel()
        do {
            _ = try await task.value
            preconditionFailure("Expected cancellation to stop the child")
        } catch is CancellationError {}
        guard let pid else { preconditionFailure("The child did not start") }
        precondition(kill(pid, 0) == -1 && errno == ESRCH, "The child must be reaped before returning")
        print("Engine bridge checks passed")
    }
}
