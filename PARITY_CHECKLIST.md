# OpenOpus — Clean-Room Parity Checklist (vs Directory Opus 13)

本清单遵循**洁净室（Clean-Room）复刻方法论**：只读取用户本机自有配置与公开交互契约，**不反编译、不复制任何闭源二进制或受版权保护的资源**。每一项均按真实状态标注并绑定自动化测例。

## 1. 动态配置兼容（实时读取本机 Directory Opus XML）
- [x] `prefs.oxc` `<colors_dark>` 动态解析（`src/dopus_config.rs`，`test_load_real_dopus_config_if_present`）
- [x] `colorgroups.oxc` 颜色组动态解析（`fg` / `bg`）
- [x] `foldercolors.oxc` 盘符规则 / 目录后缀规则 / 扩展名正则规则动态解析
- [x] `userprefs.oxc` 自定义日期/时间格式解析
- [ ] `toolbars.oxc` 自定义按钮导入（待做）
- [ ] `lister_hotkeys.oxc` 自定义快捷键导入（待做）

## 2. 视觉与交互契约（像素级对齐）
- [x] 顶部原生菜单栏 `#001e3c`（`File / Edit / Tools / View / Help`）
- [x] 扁平无框纯矢量工具栏（静止透明，悬停半透明青蓝框）
- [x] 收藏夹栏（一体化可点击按钮、青蓝悬停框、中键新标签、右键移除）
- [x] Source 绿 `#003c00` / Dest 橙 `#bd5f00` 满宽位置栏 + 内凹 `#000a14` 路径框 + 青蓝 `>` 箭头 + 分段悬停胶囊
- [x] 面包屑绝对路径跳转（`test_breadcrumb_segments_windows_absolute`）
- [x] 过滤框按 `Ctrl+F` 按需弹出、`Esc` 清空收起
- [x] 表头 `21px` `#0051a2` + `Name | Ext | Size | Date` + 可拖拽持久化列宽
- [x] 行高 `19px` + 文件夹青色 `>` 箭头 + 黄色矢量文件夹 + 彩色文档图标
- [x] `Mod30days` 橄榄绿整行高亮 + 选中橙底 `#b75b00` + 面板隔离悬停高亮
- [x] 正常系统箭头指针（`selectable_labels = false`）
- [x] 底部标签栏（盘符前缀、截断、黄色小文件夹、中键关闭）
- [x] 分栏状态栏 + 磁盘剩余空间容量条（`GetDiskFreeSpaceExW`）
- [x] 状态栏点击弹出文件类型占比饼图（纯矢量饼图 + Top 8 扩展名字节占比）
- [x] 文件夹内联展开（Expandable Folders，点击左侧 `>` 直接展开/折叠子目录，含递归缩进）

## 3. 核心文件管理能力
- [x] 标准浏览 / Flat View（`Ctrl+B`）
- [x] 异步后台复制 / 移动 / 删除（进回收站）+ 进度条
- [x] 双栏拖拽（复制 / `Shift` 移动）+ 外部资源管理器拖入
- [x] `Ctrl+C / X / V` 剪贴板、`F2 / F5 / F6 / F7 / F8`
- [x] 批量重命名 + 纯 Rust 正则模式（`$1..$9` 捕获组，4 组单测覆盖）
- [x] 目录同步对比（`Ctrl+S`）
- [x] ZIP 打包 / 解压 / 虚拟双击浏览（`test_read_zip_entries_roundtrip`）
- [x] 属性面板（`Alt+Enter`）
- [x] 预览窗格（文本/代码/图片缩略图/Hex）
- [x] 重复文件查找器（同大小预筛 + 64位 FNV-1a 内容哈希 + 一键回收站去重，`Ctrl+Shift+D`）
- [x] Everything 瞬时搜索集成（优先调用 `es.exe`，未安装自动无缝回退 Rust WalkDir，`Ctrl+Shift+F`）
- [x] 文件集合（Collections：右键加入 `[Marked]`、搜索结果存为 `[Search]`、面板内直接打开操作）
- [x] 锁定标签（右键锁定防误关）& 标签组（Saved Tab Groups 保存/一键恢复双栏多标签工作区）
- [x] 后台操作队列暂停 / 继续 / 取消（`OpControl` 原子控制）
