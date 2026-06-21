# Git Wrapper 使用指南

## 构建完成 ✅

已成功编译三个程序：
- `dist/git.exe` (230KB) - 调度器
- `dist/git-wrapper.exe` (1.5MB) - GitHub 专用 git 客户端
- `dist/git-clone.exe` - 独立 clone-only 程序

## 安装步骤

### 1. 复制包装器文件到目标目录

将包装器需要的两个文件复制到同一目录，例如：
```
C:\tools\git-wrapper\
  ├── git.exe
  └── git-wrapper.exe
```

`git-clone.exe` 是独立程序，可按需复制到任意 PATH 目录；它不需要 `ORIGINAL_GIT_EXE`，也不需要与 `git.exe` / `git-wrapper.exe` 放在同一目录。它仅用于 clone，只接受 `git-clone clone <url> <dir>`，除此以外没有任何 git 功能。

### 2. 设置环境变量

**方法 A - 系统环境变量（推荐，永久生效）：**

1. 打开"系统属性" → "环境变量"
2. 在"系统变量"或"用户变量"中添加：

```
变量名: ORIGINAL_GIT_EXE
变量值: C:\Program Files\Git\bin\git.exe
```

或使用命令行：
```powershell
# PowerShell (管理员)
setx ORIGINAL_GIT_EXE "C:\Program Files\Git\bin\git.exe" /M
```

**方法 B - 临时设置（当前会话）：**

```powershell
# PowerShell
$env:ORIGINAL_GIT_EXE = "C:\Program Files\Git\bin\git.exe"
```

### 3. 添加到 PATH

将 `C:\tools\git-wrapper` 添加到 PATH 环境变量的**最前面**（在原始 git 路径之前）。

**PowerShell (管理员)：**
```powershell
# 查看当前 PATH
$env:PATH

# 添加到 PATH（当前会话）
$env:PATH = "C:\tools\git-wrapper;" + $env:PATH

# 永久添加（系统级）
[Environment]::SetEnvironmentVariable(
    "Path",
    "C:\tools\git-wrapper;" + [Environment]::GetEnvironmentVariable("Path", "Machine"),
    "Machine"
)
```

### 4. (可选) 设置 GitHub Token

用于包装器 push，或用于 `git-clone` 克隆私有仓库时的认证：

```powershell
# 临时设置
$env:GITHUB_TOKEN = "ghp_your_token_here"

# 永久设置
setx GITHUB_TOKEN "ghp_your_token_here"
```

**生成 GitHub Token：**
1. 访问 https://github.com/settings/tokens
2. 点击 "Generate new token (classic)"
3. 勾选 `repo` 权限
4. 生成并复制 token

### 5. 验证安装

打开**新的**终端窗口（使环境变量生效）：

```bash
# 检查版本（应该指向你的 git.exe）
where git
# 输出应该是: C:\tools\git-wrapper\git.exe

# 检查环境变量
echo %ORIGINAL_GIT_EXE%
# 输出应该是: C:\Program Files\Git\bin\git.exe
```

