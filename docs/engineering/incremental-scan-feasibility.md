# FSEvents 增量扫描可行性验证

状态：**体积缓存与 FSEvents 监听均已实现**。本文记录验证过程与结论。

## 验证内容

1. **FSEvents 本身可用**：用一个最小 C 程序（CoreServices）监听 `/tmp/fse-c`，在目录内创建 4 个文件，
   回调收到 4 条事件，路径与顺序正确。说明事件源、run loop、延迟参数都正常工作。

2. **Rust 侧绑定可用**：`fsevent-sys 5.2` 能编译并链接 `FSEvents` 框架；`core-foundation-sys 0.8`
   提供 `CFArrayCreate`、`CFRunLoopGetCurrent`、`kCFRunLoopDefaultMode`。

3. **直接 FFI 有真实陷阱**：手写回调时遇到两处问题——`FSEventStreamCallback` 的签名要求
   `*mut c_void` 而非 `*const`；`FSEventStreamContext` 在 5.x 中字段名是 `copy_description`。
   此外事件回调不会自己执行，必须主动 pump run loop（`CFRunLoopRunInMode`），否则进程看起来
   「启动后立刻退出」。这些细节说明**不要手写 FFI**，应使用 `fsevent` 或 `objc2-core-services` 这类封装。

## 性能基线

在本机（Apple Silicon，APFS）测得：

| 场景 | 耗时 |
| --- | --- |
| 40 个项目 × 500 文件的合成树，全量扫描 | 0.07 s |
| 真实开发目录 `~/dev`（约 290 个产物） | 2.6–3.3 s |
| 全局缓存扫描（含 1.7 GB pnpm store 统计） | 0.4–2.3 s |
| `~/Library` 目录分析 | 5.0 s |

对照：仅为 80 个目录做 `stat` 只需 0.2 ms。

## 结论

**增量扫描在合成场景下收益巨大，在真实场景下收益有限。**

差别来自扫描成本的结构：合成树只有 80 个目录、2 万个文件且缓存命中，全量扫描本就只要 70 ms；
真实目录的 3 秒里，大部分时间花在遍历 `node_modules` 内部统计体积（`dir_size`），而不是
枚举项目根目录。索引能跳过的是「项目根枚举」这一步（毫秒级），跳不过「已变动项目的体积重算」。

因此若要实现，正确的切分不是「跳过未变动目录」，而是：

1. 索引缓存每个产物的 `(mtime, size)` 与已算好的体积；
2. 全量扫描时只 `stat` 产物根目录，`mtime` 未变则复用缓存体积；
3. FSEvents 用来在后台标记「哪些产物根脏了」，让下一次扫描知道哪些缓存条目要作废。

这样能省掉的是 `dir_size` 的重复遍历，而它正是 3 秒里的主要部分。

## 已实现：持久化体积索引

`core/src/size_cache.rs` 把每个产物的体积缓存到 `~/.cleanx/index.json`，扫描时先比较缓存条目的
校验信息再决定是否复用。

校验信息包含两组合计七项：目录自身的 `(device, inode, mtime)`，以及**直接子项的数量与最新 mtime**。
第二组是必需的——原地改写一个文件不会更新其父目录的 mtime，只用目录信息会读到过期体积。
这一点在实现时用测试复现过：加子项能被检测到，原地改写最初读到了旧值，补齐子项校验后才正确。

实测（`~/dev`，293 个产物）：

| 场景 | 耗时 |
| --- | --- |
| 冷启动（无索引） | 3.5 s |
| 热启动（索引命中） | 0.73–0.83 s |
| 缓存结果与全量扫描对比 | 293 项体积完全一致 |

失效策略：索引损坏或版本不符时整体丢弃；条目超过 20,000 时按 mtime 保留最新的；写入走原子替换。

## FSEvents 接入

`core/src/watch.rs` 用 `notify` 的 FSEvents 后端监听项目根目录，把事件收敛成「脏子树」集合：

- 任何事件都把其所在目录标脏并立即从索引移除；
- 丢失批次（`MustScanSubDirs`、`UserDropped`、`KernelDropped`）按报告路径整体标脏；
- 监听进程把脏标记持久化到 `~/.cleanx/dirty.json`，任何后续 `cleanx scan` 都会读取并
  重算这些子树，扫描成功后清空文件。

脏标记的匹配是双向的：既覆盖「变更在标记路径之下」，也覆盖「变更在更深层」——后者正是目录
stamp 无法发现的场景。

实测闭环（`node_modules/deep/a.bin` 从 64 KB 改写为 320 KB）：

```
冷扫描          65536
监听器运行中改写
下次扫描        327680   ← 正确重算
dirty.json      已清空
```

`cleanx watch` 会常驻维护索引；不运行它时，目录 stamp 仍能覆盖绝大多数变化，只有深层原地改写
会读到旧值。

事件丢失率的实测见 [fsevents-drop-rate.md](fsevents-drop-rate.md)。

## 未验证的部分

- FSEvents 在 Full Disk Access 缺失时对受保护目录的行为。
- 外置卷、网络卷上的事件丢失率。
- 长期运行时的文件描述符与内存占用。
