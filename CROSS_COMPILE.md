# 跨平台编译指南

## 快速索引

- **在 Windows 上编译 Windows 版**: `build-windows.bat`
- **在 Linux 上编译 Linux 版**: `./build-linux-native.sh`
- **使用 WSL 编译 Linux 版**: 见下方说明

---

## 方法 1: 本地编译（推荐）

### Windows → Windows

在 Windows 命令行中：
```batch
build-windows.bat
```

产物位置：
- `dist/git.exe` (230KB)
- `dist/git-wrapper.exe` (1.5MB)
- `dist/git-clone.exe` (独立 clone-only 工具)
### Linux → Linux

在 Linux 终端中：
```bash
chmod +x build-linux-native.sh
./build-linux-native.sh
```

产物位置：
- `dist/git` (x86_64)
- `dist/git-wrapper` (x86_64)
- `dist/git-clone` (独立 clone-only 工具)
---

## 方法 2: 使用 WSL（在 Windows 上编译 Linux 版）

### 安装 WSL

```powershell
# PowerShell (管理员)
wsl --install
# 重启电脑
```

### 在 WSL 中编译

```bash
# 启动 WSL
wsl

# 安装 Rust（如果未安装）
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source $HOME/.cargo/env

# 安装依赖
sudo apt update
sudo apt install -y build-essential pkg-config libssl-dev

# 进入项目目录
cd /mnt/c/Users/Administrator/project/wr/git-tools

# 编译
chmod +x build-linux-native.sh
./build-linux-native.sh
```

产物位置：
- `dist/git` (Linux x86_64)
- `dist/git-wrapper` (Linux x86_64)
- `dist/git-clone` (Linux x86_64，独立 clone-only 工具)
可以在 Windows 文件浏览器中访问：
```
C:\Users\Administrator\project\wr\git-tools\dist\
```

---

## 方法 3: 手动交叉编译（高级）

### Windows → Linux (使用 cargo-zigbuild)

```batch
# 安装工具
cargo install cargo-zigbuild

# 安装 Zig
scoop install zig
# 或从 https://ziglang.org/download/ 下载

# 添加目标
rustup target add x86_64-unknown-linux-gnu

# 编译
cargo zigbuild --release --target x86_64-unknown-linux-gnu
```

### Linux → Windows (交叉编译)

```bash
# 安装 MinGW
sudo apt install -y mingw-w64

# 添加目标
rustup target add x86_64-pc-windows-gnu

# 编译
cargo build --release --target x86_64-pc-windows-gnu
```

---

## 编译产物对比

| 平台 | git | git-wrapper | git-clone | 说明 |
|------|-----|-------------|-----------|------|
| Windows x64 | 230KB | 1.5MB | 生成于 `dist/git-clone.exe` | `git-clone` 独立使用，仅用于 clone |
| Linux x64 | ~200KB | ~2.0MB | 生成于 `dist/git-clone` | `git-clone` 独立使用，仅用于 clone |

---

## 构建脚本说明

| 脚本 | 平台 | 用途 |
|------|------|------|
| `build-windows.bat` | Windows | 编译 Windows 版并拷贝三个产物到 `dist/` |
| `build-linux-native.sh` | Linux | 编译 Linux 版并拷贝三个产物到 `dist/` |

---

## 常见问题

### Q: 如何同时获得 Windows 和 Linux 版本？

**A**: 推荐方案：
1. 在 Windows 上运行 `build-windows.bat` → 获得 Windows 版
2. 在 WSL 中运行 `./build-linux-native.sh` → 获得 Linux 版

### Q: WSL 编译报错找不到 libssl

**A**: 安装开发库：
```bash
sudo apt install pkg-config libssl-dev
```

### Q: cargo-zigbuild 编译 Linux 版本出错

**A**: 交叉编译可能遇到 C 库链接问题。推荐使用 WSL 或真实 Linux 环境。

### Q: 编译后的二进制文件能否在其他机器运行？

**A**: 
- Windows 版：需要 MSVC 运行时（通常已预装）
- Linux 版：需要 glibc（大部分 Linux 发行版已有）
- 如需完全静态链接，使用 musl 目标（但 git2-rs 可能有问题）

---

## 推荐工作流程

### 场景 1: 只需要一个平台

- **只用 Windows**: 运行 `build-windows.bat`
- **只用 Linux**: 运行 `./build-linux-native.sh`

### 场景 2: 需要分发到多个平台

1. 在 Windows 上：
   ```batch
   build-windows.bat
   ```

2. 启动 WSL：
   ```bash
   wsl
   cd /mnt/c/Users/Administrator/project/wr/git-tools
   ./build-linux-native.sh
   ```

3. 现在 `dist/` 目录包含所有平台的二进制文件

4. 分发：
   - Windows 包装器：`dist/git.exe` + `dist/git-wrapper.exe`
   - Windows 独立工具：`dist/git-clone.exe`（无需包装器配置；仅用于 clone，除此以外没有任何功能）
   - Linux 包装器：`dist/git` + `dist/git-wrapper`
   - Linux 独立工具：`dist/git-clone`（无需包装器配置；仅用于 clone，除此以外没有任何功能）

---

## 自动化构建（可选）

### GitHub Actions 示例

创建 `.github/workflows/build.yml`：

```yaml
name: Build

on: [push, pull_request]

jobs:
  build-windows:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v3
      - uses: actions-rs/toolchain@v1
        with:
          toolchain: stable
      - run: build-windows.bat
      - uses: actions/upload-artifact@v3
        with:
          name: windows-binaries
          path: dist/*

  build-linux:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v3
      - uses: actions-rs/toolchain@v1
        with:
          toolchain: stable
      - run: sudo apt install -y pkg-config libssl-dev
      - run: chmod +x build-linux-native.sh && ./build-linux-native.sh
      - uses: actions/upload-artifact@v3
        with:
          name: linux-binaries
          path: dist/*
```

---

## 总结

**最简单的方法：**
- Windows 用户：直接运行 `build-windows.bat`
- Linux 用户：直接运行 `./build-linux-native.sh`
- 需要两个平台：在 Windows 上先编译 Windows 版，然后进 WSL 编译 Linux 版

**不推荐的方法：**
- 交叉编译（除非你知道自己在做什么）
- Docker（增加复杂度，本项目不需要）
