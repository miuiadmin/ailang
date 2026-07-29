#!/usr/bin/env bash
#
# setup-cargo-sweep.sh —— 安装/更新 cargo-sweep 共享 target 磁盘限额（macOS launchd）
#
# 作用：每周固定时间跑 `cargo-sweep sweep --maxsize <N>`，删共享 target 里最旧的产物
#       直到 target < 上限。配套全局 ~/.cargo/config.toml 的 target-dir（限额作用于该共享目录）。
#
# 可复现：本脚本进 repo，换机器/协作者 clone 后跑一次即重建定时任务，不依赖手写 plist。
# 幂等：可重复运行；改限额/周期改环境变量后重跑即更新。
#
# 用法：
#   scripts/setup-cargo-sweep.sh               # 安装/更新（默认 5GB / 每周日 03:17）
#   scripts/setup-cargo-sweep.sh uninstall     # 卸载定时任务（保留 cargo-sweep 本体）
#   CARGO_SWEEP_MAXSIZE=8GB scripts/setup-cargo-sweep.sh   # 临时改限额
#
# 环境变量（均可选）：
#   CARGO_SWEEP_MAXSIZE   target 上限，默认 5GB
#   CARGO_SWEEP_WEEKDAY   周几（周日=7 周一=1 ... 周六=6），默认 7
#   CARGO_SWEEP_HOUR      小时（0-23），默认 3
#   CARGO_SWEEP_MINUTE    分钟，默认 17
#   CARGO_SWEEP_WORKDIR   WorkingDirectory（任一 cargo workspace 根即可），默认本 repo 根

set -euo pipefail

# ── 平台守卫：launchd 仅 macOS ──
if [ "$(uname)" != "Darwin" ]; then
  echo "✗ launchd 仅 macOS 可用，本机=$(uname)。Linux 请改用 cron/systemd timer。" >&2
  exit 1
fi

# ── 可配置参数（环境变量优先）──
MAXSIZE="${CARGO_SWEEP_MAXSIZE:-5GB}"
WEEKDAY="${CARGO_SWEEP_WEEKDAY:-7}"
HOUR="${CARGO_SWEEP_HOUR:-3}"
MINUTE="${CARGO_SWEEP_MINUTE:-17}"
LABEL="com.ailang.cargo-sweep"
WORKDIR="${CARGO_SWEEP_WORKDIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"

CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
SWEEP_BIN="$HOME/.cargo/bin/cargo-sweep"
PLIST="$HOME/Library/LaunchAgents/${LABEL}.plist"
LOG_DIR="$HOME/Library/Logs"
LOG_FILE="$LOG_DIR/cargo-sweep.log"

# ── 卸载分支 ──
if [ "${1:-}" = "uninstall" ]; then
  echo "→ 卸载 $LABEL"
  launchctl unload "$PLIST" 2>/dev/null || true
  rm -f "$PLIST"
  echo "✓ 已卸载定时任务（plist 已删）。cargo-sweep 本体保留；如需移除：cargo uninstall cargo-sweep"
  exit 0
fi

# ── 确保 cargo-sweep 已装 ──
if [ ! -x "$SWEEP_BIN" ]; then
  echo "→ cargo-sweep 未装，开始 cargo install（首次需编译，约 1-3 分钟，受 jobs=1 约束）..."
  "$CARGO" install cargo-sweep --locked
fi

# ── 生成 plist（路径全部 $HOME 动态化，换机/换用户通用）──
mkdir -p "$HOME/Library/LaunchAgents" "$LOG_DIR"
cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- $LABEL —— 共享 target 磁盘限额（由 scripts/setup-cargo-sweep.sh 生成，勿手改；改环境变量重跑脚本）-->
<!-- 每 Weekday=$WEEKDAY $HOUR:$MINUTE 跑 cargo-sweep --maxsize ${MAXSIZE}：删最旧产物直到 target < ${MAXSIZE}。
     手动触发：launchctl kickstart -k gui/\$(id -u)/$LABEL
     看日志：  tail $LOG_FILE -->
<plist version="1.0">
<dict>
    <key>Label</key><string>$LABEL</string>
    <key>ProgramArguments</key>
    <array>
        <string>$SWEEP_BIN</string>
        <string>sweep</string>
        <string>--maxsize</string>
        <string>${MAXSIZE}</string>
    </array>
    <key>WorkingDirectory</key><string>$WORKDIR</string>
    <key>EnvironmentVariables</key>
    <dict>
        <key>PATH</key><string>$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
        <key>HOME</key><string>$HOME</string>
    </dict>
    <!-- 周日=7, 周一=1 ... 周六=6 -->
    <key>StartCalendarInterval</key>
    <dict>
        <key>Weekday</key><integer>$WEEKDAY</integer>
        <key>Hour</key><integer>$HOUR</integer>
        <key>Minute</key><integer>$MINUTE</integer>
    </dict>
    <key>StandardOutPath</key><string>$LOG_FILE</string>
    <key>StandardErrorPath</key><string>$LOG_FILE</string>
    <key>RunAtLoad</key><false/>
</dict>
</plist>
EOF
echo "✓ 生成 plist：$PLIST"
echo "    maxsize=${MAXSIZE}  周$WEEKDAY $HOUR:$MINUTE  workdir=$WORKDIR"

# ── 加载（幂等：先 unload 旧的再 load）──
launchctl unload "$PLIST" 2>/dev/null || true
launchctl load "$PLIST"

# ── 验证（launchctl print 同步查询 label 是否已登记，避免 list 时序误报）──
DOMAIN_LABEL="gui/$(id -u)/$LABEL"
if launchctl print "$DOMAIN_LABEL" >/dev/null 2>&1; then
  echo "✓ 定时任务已注册：$DOMAIN_LABEL"
  echo "    手动触发：launchctl kickstart -k $DOMAIN_LABEL"
  echo "    看日志：  tail $LOG_FILE"
else
  echo "✗ 注册失败，检查 plist 语法：plutil -lint $PLIST" >&2
  exit 1
fi
