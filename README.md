# Git Wrapper Tools

一个 Git 包装器，用于在保持常规 `git` 使用方式不变的前提下，将 GitHub 相关的 git 网络操作转交给另一个专用程序处理；非 GitHub 操作继续交由原始 `git.exe` 执行。

## 功能

- **git.exe** (Git 包装器入口): 根据远程地址决定如何转发 git 调用
  - GitHub 地址 → 转交给 `git-wrapper.exe`
  - 其他地址转交给原始 `git.exe`
  
- **git-wrapper.exe**: 面向 GitHub 网络操作的专用处理程序，基于 libgit2 (git2-rs) 实现
  - 支持 clone, fetch, checkout, pull
  - 完整的 git 历史
  - 支持 HTTPS 和 SSH 认证

- **git-clone.exe**: 独立的 clone-only 程序，基于 libgit2 实现
  - 仅用于 clone：只接受 `git-clone clone <url> <dir>`
  - 除 clone 以外没有任何功能：不支持 fetch、pull、push、checkout、status 等命令，也不做包装器路由或回退
  - 不依赖 `git.exe` 或 `git-wrapper.exe`
  - 不需要设置 `ORIGINAL_GIT_EXE` 或与包装器放在同一目录

## 编译

### 前置要求

- Rust 工具链 (rustup)
- C 编译器 (MSVC on Windows)

### 编译命令

```bash
cd git-tools
cargo build --release
```

编译后的文件：
- `target/release/git.exe`
- `target/release/git-wrapper.exe`
- `target/release/git-clone.exe`
## 安装

1. 将编译好的 `git.exe` 和 `git-wrapper.exe` 放到同一目录
2. 将该目录添加到 PATH (确保在原始 git 之前)
3. 设置环境变量（仅包装器入口 `git.exe` 需要）：

```bash
# Windows PowerShell
$env:ORIGINAL_GIT_EXE = "C:\Program Files\Git\bin\git.exe"

# 或者设置系统环境变量
setx ORIGINAL_GIT_EXE "C:\Program Files\Git\bin\git.exe"
```

4. (可选) 设置 GitHub token 用于包装器 push：

```bash
# Windows PowerShell
$env:GITHUB_TOKEN = "ghp_your_token_here"

# 或者设置系统环境变量
setx GITHUB_TOKEN "ghp_your_token_here"
```

## 使用

安装后，正常使用 git 命令即可：

```bash
# 克隆 GitHub 仓库 (经由包装器转交给 git-wrapper)
git clone https://github.com/user/repo.git

# 克隆内网 GitLab 仓库 (经由包装器转交给原始 git)
git clone http://gitlab.internal/user/repo.git

# 拉取更新
git pull

# 推送更改
git push

# 独立 clone-only 程序：仅用于 clone，没有其他 git 功能
git-clone clone https://github.com/user/repo.git repo
```

## 工作原理

### git.exe (Git 包装器入口)

1. 解析命令行参数
2. 判断是否是网络命令 (clone, fetch, pull, push)
3. 检查 URL 是否指向 `github.com`
4. 根据结果将调用转交给 `git-wrapper.exe` 或 `ORIGINAL_GIT_EXE`

### git-wrapper.exe

使用 Rust 的 git2 库 (libgit2 绑定) 处理 GitHub 相关网络操作：

- **clone**: 完整克隆仓库，包含所有历史
- **fetch**: 拉取远程更新
- **pull**: fetch + fast-forward merge
- **push**: 推送本地提交


### git-clone.exe

`git-clone.exe` 是独立的 clone-only 可执行文件，不查找也不启动其他 bin，不需要 `ORIGINAL_GIT_EXE`。它不是 `git.exe` 的替代品，只用于 clone：

- ✅ `git-clone clone <url> <dir>`
- ❌ 不支持 fetch、pull、push、checkout、status、log 等任何其他 git 命令
- ❌ 不支持包装器路由或回退到原始 git
- ❌ 任何其他命令、选项或缺少目录都会失败并显示用法

### 认证

支持多种认证方式（按优先级）：

1. SSH key (`~/.ssh/id_rsa`)
2. GitHub token (`GITHUB_TOKEN` 环境变量)
3. Git credential helper

## 兼容性

### 完全兼容

- ✅ lazy.nvim 插件管理器的 `clone`, `fetch`, `checkout` 网络相关流程
- ✅ chezmoi 配置管理器的常规 GitHub clone/fetch/pull/push 流程
- ✅ 标准 GitHub clone/fetch/pull/push 工作流

### Lazy.nvim 支持的参数

- ✅ `git clone <url> --filter=blob:none --recurse-submodules --origin=origin -c core.autocrlf=false --progress -b <branch> <directory>`
- ✅ `git fetch --recurse-submodules --tags --force --progress`
- ✅ `git checkout --progress --recurse-submodules <commit-or-tag>`
- ✅ `--recurse-submodules` 通过 libgit2 子模块 API 处理，最多递归 3 层
- ⚠️ `--filter=blob:none` 会显示警告并执行完整 clone，因为 libgit2 尚不支持 partial clone

### 限制

- ⚠️ git pull 遇到非 fast-forward 合并时会提示使用原生 git；普通 `git merge` 命令仍由原生 git 处理
- ⚠️ `--filter=blob:none` 不会节省下载大小；首次安装大型插件可能更慢
- ⚠️ Git LFS 未实现；需要 LFS 的仓库仍需原生 git 支持
## 测试

```bash
# 测试 GitHub clone
git clone https://github.com/neovim/neovim.git test-repo
cd test-repo

# 测试 fetch
git fetch

# 测试 pull
git pull

# 测试 push (需要有推送权限)
echo "test" > test.txt
git add test.txt
git commit -m "test"
git push
```

## 故障排查

### git.exe 找不到 git-wrapper.exe

确保 `git.exe` 和 `git-wrapper.exe` 在同一目录下。`git-clone.exe` 是独立程序，不需要放在这里。

### 认证失败

1. 检查 SSH key 是否存在：`ls ~/.ssh/id_rsa`
2. 或设置 GitHub token：`setx GITHUB_TOKEN "ghp_..."`

### ORIGINAL_GIT_EXE 未设置

```bash
setx ORIGINAL_GIT_EXE "C:\Program Files\Git\bin\git.exe"
```

## 开发

### 项目结构

```
git-tools/
├── Cargo.toml              # 单一 Rust package，导出三个 bin
├── build.rs
└── src/
    └── bin/
        ├── git.rs          # git.exe 源码
        ├── git-clone.rs    # git-clone.exe 源码
        └── git-wrapper/    # git-wrapper.exe 源码
            ├── main.rs
            ├── args.rs
            └── submodule.rs
```

### 调试

```bash
# 编译 debug 版本
cargo build

# 设置环境变量
export ORIGINAL_GIT_EXE=/usr/bin/git

# 测试
./target/debug/git clone https://github.com/user/repo.git
```

## License

MIT
