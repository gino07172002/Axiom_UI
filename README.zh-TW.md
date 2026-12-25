<p align="center">
  <img src="assets/axiom-ui-logo.jpg" alt="Axiom UI Framework Logo" width="760">
</p>

<p align="center">
  <a href="README.md">English</a> | <strong>繁體中文 (Traditional Chinese)</strong> | <a href="docs/AI_DESIGN_GUIDE.zh-TW.md">AI 設計與 Token 效率指引</a> | <a href="docs/QUICKSTART.md">快速開始</a>
</p>

# Axiom UI Framework

**以 Rust 打造的 AI-first、低 Token、保留模式（Retained-Mode）、GPU 加速通用 UI 框架（`wgpu 24` / `winit 0.30` / `cosmic-text 0.19`）。**

Axiom UI 將三大類產品目標統一在**同一套強型別 UI IR、單一保留模式 Runtime 與 GPU 渲染器**上，且**完全不依賴任何遊戲引擎或 `egui`**：

1. **獨立桌面程式與專業編輯器工具**（對標 Qt / WPF / Unity Editor / Blender 密度）：提供簡潔的 `axiom-ui::App` SDK、34 種內建標準互動元件（`Button`、`Checkbox`、`Toggle`、`RadioButton`、`Slider`、`Input`、`TextArea`、`ComboBox`、`ListBox`、`ScrollView`、`TreeView`、`TableView`、`PropertyGrid`、`MenuBar`、`ContextMenu`、`Tabs`/`Dock`、`Splitter`、`Dialog`/`Modal`、`ColorPicker`、`FilePicker`（`rfd`）、`Chart`、`Donut`）、閒置休眠按需重繪（`ControlFlow::Wait`）、`cosmic-text` HarfBuzz / BiDi / 中日文 / Emoji 文字塑形、OS 剪貼簿（`arboard`）與 AccessKit 語意樹快照。
2. **工業監控 HMI 與現代宣告式儀表板**（對標 SCADA / CSS / QML / Slint）：以縮排語法 **AUL（Axiom UI Language）** 撰寫介面，支援 Flex / Grid / Block / Stack / Anchor 排版、強型別響應式資料綁定（`@path`、`<-> path`）、高頻遙測更新、內建圖表與 100–200% DPI 縮放。
3. **AAA 遊戲 UI 與高自由度圖形介面**（對標 UI Toolkit / UMG / RmlUi）：可透過 `UiSession`（`LoadOp::Load`）無縫疊加於外部 `wgpu 24` 3D 場景之上；將控制項語意（`Control`）與可熱替換外觀（`Skin`：`Classic` / `Studio` / `Modern` / `Arcane` / `Graphic`）完全解耦，並內建不規則 `hit_polygon` 命中區、圓形/多邊形遮罩、群組透明度圖層、混合模式、`naga` 驗證 WGSL 自訂材質、放射狀/路徑自訂排版（`layout=radial`/`path`）、九宮格縮放、動畫補間與外部 `RenderTexture` 合成。

---

## 快速開始（`axiom-ui` SDK）

```toml
[dependencies]
# 完整桌面 SDK（Standalone winit + Embedded wgpu + Headless）
axiom-ui = { git = "https://github.com/gino07172002/Axiom_UI", tag = "v0.11.0-m11c" }

# 輕量嵌入 / 無頭模式（不含 winit / rfd / arboard 依賴！）
# axiom-ui = { git = "https://github.com/gino07172002/Axiom_UI", tag = "v0.11.0-m11c", default-features = false }
```

> **嵌入 `wgpu 24`、完整浮動 Dock、內嵌 IME 與引擎遷移對齊（`v0.11.0-m11c`）**：
> - **引擎嵌入與渲染最佳化（`M10a`）**：`UiSession` 支援 `prepare(...)`（預熱管線與字形圖集，release 第 0 幀 `2.04 ms`）、`encode_to_view(...)`（直接錄進宿主 `&mut wgpu::CommandEncoder`、`&wgpu::TextureView` 與選配 GPU timestamp writes，內建持久化 GPU Buffer 與 `DisplayList` 繪製快取，release 快取重播平均 `0.11 ms`）、無派送 `hit_test(surface_id, x, y)`、HDR `Rgba16Float` 目標、跨裝置自動重建、共用 `App::fonts(Arc<FontSystem>)`、無外框 `Overlay` 根節點、`WrapRow`、`pointer_events=none` 與 `:focus-visible`。
> - **互動式編輯器控制項與執行期能力（`M10b`）**：結構化 `TableView` 儲存格（顏色/徽章/圖示/連結/按鈕/多選/`stick_to_bottom`）搭配增量串列寫入（`push_list_item`/`extend_list`/`splice_list`）與零複製串列借用（4,000 列結構化 Console 增量追加＋重繪 release 平均 `0.959 ms`）、執行期 `for` 迴圈指令參數插值、`TreeView`（穩定 ID、展開收合、自訂圖示、多選、`F2`/雙擊行內改名、拖曳重排/換父節點）、框架層 Drag & Drop 與 `ViewportHole` 拖放、互動式 `Dock`/`DockView`（`DockController` JSON 儲存/載入、即時分割拖曳、分頁拖放停靠）、多層巢狀 `MenuBar`/`ContextMenu`、`FloatingWindow`、2D `ScrollView`、錨定 `Popup`、`Button`/`Tabs` 貼圖圖示，以及 `G-50`..`G-54` 轉譯/渲染追蹤修正。
> - **精細編輯器控制項、任意網格與輸入補齊（`M10c`）**：全域純文字/多行富文本/停用態 `tooltip`（`disabled_tooltip`、`tooltip_delay_ms`）、可拖曳與行內輸入 `NumberInput`（`speed`/`step`/`unit`/`prefix`/多選混合值 `"—"`/放開單次提交）、`Collapsible` 收合區塊與 `Grid striped=true`、`TextArea` 逐 span 語法著色（WGSL/Rust/自訂）＋波浪錯誤底線＋不換行水平捲動、RGBA/HSV 彈出式 `ColorPicker`、三態 `Checkbox`（`indeterminate`）、`Spinner`、`Link`、`Text truncate=true` 省略號、任意索引三角網格 `DisplayCmd::DrawMesh`（GPU＋CPU 參考一致）、`UiKeyEvent::physical_key`＋純修飾鍵捕捉（`capture_modifiers=true`）、`needs_repaint()`，以及 `G-55` 非 modal 頁面與底層面板統一 `z` 排序。
> - **引擎實測回饋修正與零複製最佳化（`M10d`–`M10e`）**：字重感知文字量測與快取（`G-58`/`G-61`）、`Text` 排版與繪製內距一致（`G-64`）、實測寬度 `Button`/`Badge`/`Link`/`Checkbox`（`G-65`）、純色與置中標籤 `Progress`（`G-66`）、精確 `i64` 條件比較（`G-56`）、純透明度 `Layer` 直接合成（`G-63`）、極小視窗捲軸防當機保護（`G-62`/`G-68`）、ADV session bar 單行量測對齊（`G-67`）、`on press: emit` 指令權限自動授權與 `CommandPermissions` API（`G-70`），以及 `encode_to_view`/`render_to_texture` 零複製 `resolve_frame_ref` 快取借用（`G-69`）。
> - **Dock 浮動視窗與溢出選單、內嵌 IME、鍵盤/可捲動選單與文字整形快取（`M11`–`M11c`）**：`Dock` 完整繪製與操作浮動視窗（`DockWorkspace::windows` 移動/縮放/分頁拖出成窗/拖回主區＋`CompositeChildLayer` 階層合成，`G-82`）、逐分頁 `DockPaneMeta`（獨立標題/圖示/個別 `closable`）與可點擊捲動「…」溢出選單（`G-83`）、無 `desktop` feature 下亦可用的 `UiSession::{ime_preedit, ime_commit, ime_cursor_area}`（`G-85`）、連續文字輸入免先排版同步（`G-86`）、`MenuBar`/`ContextMenu` 完整鍵盤導覽＋超長選單捲動＋`disabled_tooltip`（`G-77`/`G-78`/`G-88`）、`screen_rect`/`visible_rect`/`scroll_into_view`（`G-76`）、綁定 `Slider` 跟隨宿主改值與 `decimals`/`show_value`（`G-74`/`G-75`）、`Button` `text_align`＋右側圖示（`G-73`/`G-81`）、`seguisym.ttf` 符號字型備援（`G-72`）、非互動 `Image` 元件＋`0..1` 正規化 UV 與紋素比例 `fit="contain"/"cover"`（`G-79`/`G-80`）、`NineSlice`/`GlyphItem` 再匯出（`G-71`）、`FontSystem::shape_text_styled_cached` 文字整形快取（`G-87`）、提示框自動折行與跨 session `TooltipOverlay`（`G-100`/`G-84`）、依實際容器寬度換算＋像素位置 `Splitter`（`G-101`）、虛擬化 `TileGrid`/`GridView`＋拖出面板 `DropExternal` 跨 session 拖放（`G-102`），以及 15 輪 Codex 對抗式審查強化（零複製索引 hit-test、統一焦點與覆蓋層還原、補丁保留型別約束與 35 組新增回歸測試）。
> - **文字編輯、GPU 反鋸齒與排版修正（`M12`）**：`Input`/`TextArea` 可用滑鼠拖選（`G-95`/`G-122`）、`Input` 過長的文字跟著游標捲動（`G-96`）、`TextArea` 游標保持可見、捲軸可拖動、滾輪停在內容邊界（`G-122`）、欄位改編輯別的對象時用 `reset_edit_state` 清掉復原紀錄（`G-92`）、GPU 上的幾何圖形、線與弧都有反鋸齒（`G-120`）、折行文字依所在欄位實際分到的寬度量高（`G-91`）、沒有空間的部分不再讓整個畫面失敗（`G-94`）、只有按下時取得捕捉的滑鼠鍵放開才會結束捕捉（`G-89`）、`Overlay` 中上層元件沒用到的滾輪會交給下面的清單（`G-93`）、點擊之後提示會再出現（`G-121`），以及 `Grid cols=N` 真的排成 N 欄。

```rust
use axiom_ui::App;

fn main() -> anyhow::Result<()> {
    App::new()
        .title("系統設定")
        .size(640, 480)
        .load_aul(r#"
use Studio
Window #root "系統設定":
  Column pad=16 gap=10 fill:
    Text "應用程式設定" font=18 weight=700
    Input #name placeholder="工作站名稱" <-> settings.name
    Toggle #mon "啟用監控" <-> settings.enabled
    Slider #interval min=1 max=60 step=1 <-> settings.interval
    Button #save "儲存" bg=$accent color=#ffffff -> save
"#)
        .state("settings.name", "Axiom Station")
        .state("settings.enabled", true)
        .state("settings.interval", 15.0)
        .command("save", |ctx| {
            let name = ctx.get_str("settings.name").unwrap_or("");
            ctx.set("status", format!("已儲存 {name}"));
        })
        .run() // 或改用 .into_session() 嵌入 wgpu 程式，或 .into_headless() 進行無頭自動化測試！
}
```

Standalone（`App`）、Embedded（`UiSession`）、Headless（`HeadlessApp`）與自訂控制項（`WidgetPaintProvider`）完整教學請見 [docs/QUICKSTART.md](docs/QUICKSTART.md)。

> **擴充與接手開發必讀（AI Agent 設計規範）**：凡新增控制項、屬性、排版、渲染能力或 AUL 語法前，請務必先閱讀 [docs/AI_DESIGN_GUIDE.zh-TW.md](docs/AI_DESIGN_GUIDE.zh-TW.md)（[English](docs/AI_DESIGN_GUIDE.md)），遵守「**語意壓縮而非字元壓縮**」七層級 Token 最佳化原則、`ARCH-01` 架構邊界、零破壞性擴充掛鉤與交付前檢查清單，避免功能擴充偏離設計主軸。

---

## 目前採用的 UI 格式：AUL（Axiom UI Language）完整說明

Axiom UI 使用 **AUL（`.aul`）** 作為主要 UI 宣告與 AI 編輯格式。它是一種嚴格兩空白縮排的宣告式語言，會直接編譯為強型別 Canonical IR（`AuthorDocument` → `CompiledTemplate`），具備精確的行列錯誤定位（`SourceSpan`）與無損標準格式化器（Canonical Formatter）。

### 1. 文件結構與語法規則

- **檔頭宣告**：每份 AUL 檔案頂端必須以 `use <Theme>` 指定主題（內建 `Classic`、`Studio`、`Modern`、`Arcane`、`Graphic`，亦可自行註冊），且整個文件包含**唯一一個根節點**（如 `Window` 或 `Panel`）。
- **嚴格兩空白縮排**：每層縮排固定為 **2 個半形空白**（禁用 Tab，會回報 `indentation_error`）。凡是帶有子節點、屬性區塊、狀態規則或事件處理器的行，行尾必須加冒號 `:`。
- **註解**：單行或行尾使用 `// ...`（`#` 專用於穩定節點 ID `#id`，不可作註解）。
- **精簡重複列（`with` 區塊）**：`with <Prefix>:` 會在建樹前自動把每個子行展開成 `<Prefix> <子行>`，大幅減少清單重複前綴。

### 2. 節點語法結構

```aul
<元件種類> [#穩定ID] [.樣式類別...] ["主文字" | @唯讀路徑] [屬性=值...] [旗標...] [<-> 雙向綁定路徑] [-> 指令名稱][:]
```

- **穩定節點 ID（`#id`）**：提供給局部修補（`patch`）、AI 檢視器（`AiInspector`）、無頭測試（`click_id`）及 Keyed Reconciliation 使用的穩定識別符。未寫 `#id` 但具備唯一 `<-> path` 的控制項會自動取得確定性 `bind:<path>` 身份（同份文件若有多個匿名節點重複綁定同一路徑，編譯器會主動報錯要求顯式 `#id`）。
- **樣式類別（`.name`）與內建主題語意樣式（`M9`）**：依確定性順序層疊套用 `style`。全部 5 套內建主題（`Studio`、`Graphic`、`Arcane`、`Classic`、`Modern`）皆直接提供標準語意樣式：`.Primary`、`.Danger`、`.Secondary`、`.Subtle`、`.SidePanel`、`.BottomPanel`、`.CardPanel`、`.CardCompact`、`.Heading`、`.Subheading`、`.Muted`、`.Viewport`、`.ToolRow`、`.VDivider`、`.HDivider`（文件自訂 `style Name:` 永遠優先覆蓋內建樣式）。
- **Schema 驅動位置參數（`M9`）**：`"字串"` 或 `@state.path` 依 `Catalog::positional_prop` 自動對應主要屬性（`Text`/`Button`/`StatusBar` 對應 `text`、`MenuBar`/`ComboBox`/`ListBox`/`ContextMenu` 對應 `options`、`Tabs` 對應 `tabs`、`Input` 對應 `placeholder`、`TableView` 對應 `columns`、`TreeView`/`PropertyGrid` 對應 `rows`）。
- **資料作用域、綁定與指令（`M9`）**：
  - `scope=editor` 附掛於任何容器節點時，會於編譯期自動展開子樹內所有相對綁定（`@play_label` → `editor.play_label`、`<-> show_grid` → `editor.show_grid`）至標準 Canonical IR；加前導 `/`（如 `@/system.fps`）即可跳脫存取根作用域，或用 `scope=/` 重設作用域。
  - `@path` — 唯讀響應式資料綁定（如 `rows=@console_rows`、`value=@stat_atk`、`Text @/system.fps`）。
  - `<-> path` — 雙向強型別資料綁定，自動將 `Input`、`TextArea`、`Slider`、`Toggle`、`Checkbox`、`ComboBox`、`Tabs`、`TreeView`、`TableView`、`ColorPicker`、`FilePicker` 等控制項寫回宿主狀態。
  - `-> action` 或 `-> action(arg)` — 觸發時送出的型別化宿主指令。
  - `App::run` 內建即時系統遙測路徑：`@system.fps`、`@system.dpi`、`@system.frame_ms`。
- **主題 Token、受限運算式與複合簡寫**：
  - `$token` — 經 `Catalog` 驗證的語意主題 Token（如 `$bg`、`$surface`、`$text`、`$muted`、`$border`、`$accent`、`$danger`、`$success`、`$warning`、`$radius.md`、`$space.md`）。
  - `=expr` — 無 `eval` 的安全純運算式（最大 AST 深度 64，嚴格檢查有限數值）。
  - 線性漸層：`bg=linear(135, #1e293b 0%, #0f172a 100%)`。
  - 編譯期正規化複合簡寫：`offset=10,-10`（展開為 `x`/`y` `Length::Px`）、`range=0.2..3.0`（展開為有限數值 `min`/`max`）。
- **簡寫屬性別名與旗標**：
  - 編譯器會自動正規化簡寫屬性：`w`（`width`）、`h`（`height`）、`min_w`/`max_w`/`min_h`/`max_h`、`pad`（`padding`）、`bg`/`fill`（`background`）、`fg`（`color`）、`stroke`（`border`）、`sw`（`stroke_width`）、`rot`（`rotation`）、`z`（`z_index`）、`row`（`row_height`）。
  - 常用布林旗標：`fill`、`center`、`wrap`、`virtual`、`pan`、`zoom`、`modal`、`hidden`、`disabled`、`pause`、`escape`、`hit`、`focus`。

### 3. 互動狀態、補間動畫、流程控制與可重用定義

```aul
use Studio

// 可重用樣式：內含行內互動狀態與補間動畫
style PrimaryBtn:
  bg=$accent color=#ffffff radius=6 pad=8
  hover bg=$accentHover
  pressed bg=$accentActive
  disabled opacity=0.45
  transition bg 140ms ease-out

// 強型別可重用元件（支援預設參數值）
component MetricCard(title:string, val:string, accent:color=$accent):
  Card bg=$surface border=$border radius=8 pad=12 gap=6 fill:
    Text @title font=12 color=$muted
    Text @val font=22 weight=700 color=@accent

// 宣告式受限行為（安全私密狀態與指令發射）
behavior PressCounter:
  on pointerdown:
    request_capture
  on pointerup:
    release_capture
    emit increment

// 根節點樹：結合條件渲染、Keyed 迴圈與非矩形按鈕
Window #root "Axiom 監控儀表板":
  Column bg=$bg pad=14 gap=10 fill:
    Row gap=10 h=96:
      MetricCard title="每秒請求數" val=@kpi.rps
      MetricCard title="p95 延遲" val=@kpi.p95 accent=#3ec480
    if @alerts.has_active:
      Panel #alert_banner bg=#3b1820 border=$danger radius=6 pad=8:
        Text @alerts.headline color=#ffb4bd
    Column #list gap=4:
      for item in @services key=item.id:
        Text @item.name font=13
    Row gap=12 align=center:
      Button #deploy .PrimaryBtn "立即部署" w=120 h=34 -> deploy_now
      Button #equip "裝備配置" w=160 h=38 hit_polygon="0.10,0 1,0 0.90,1 0,1" -> equip
```

其他支援語法與進階屬性：
- `repeat i 6:` — 固定次數 Keyed 重複展開。
- `with Button w=64 h=30:` — 同質兄弟節點精簡前綴展開。
- `skin <name> <json>` — 宣告式 `SkinDef`，可即時更換控制項外觀而不改變語意與鍵盤無障礙角色。
- 遊戲與圖形屬性：`viewport_hole=true`（透明視口洞）、`external_surface=<id>`（外部 3D 紋理）、`material="<wgsl_id>"`（自訂 WGSL 著色器）、`mask_shape=circle|rounded|polygon`、`hit_polygon="x0,y0 ..."`、`layout=radial|path`、`anchor=top-left|center|bottom-right|...`。

### 4. 交易式原子局部修補格式（`patch` — AI 低 Token 修改核心）

AI 或工具修改畫面時不需要重寫整份 UI 檔，而是送出帶版號驗證（`rev=N`）的原子修補區塊（`DocumentStore::apply_patch_aul`）：

```aul
patch document rev=3:
  #inspector w+=40
  set #deploy text="部署 v2" w=150 bg=#2563eb
  set #alert_banner border=unset
  move #deploy parent=#footer index=0
  remove #legacy_hint
```

- 同時支援絕對設值（`w=150`）與相對數值增減（`w+=40`、`w-=15`、`PatchOp::AdjustProp`，單行相對修補僅需 **13 `o200k` tokens**！）。
- 支援範圍（Scope）：`document`、`style`、`component`、`override`；若需新增子節點可透過強型別 `PatchOp::InsertNode`（JSON / Rust 交易 API）執行。
- 只要 `rev=N` 過期、目標 `#id` 不存在、型別錯誤、違反非負長度約束或重複 ID，整筆交易會**全數回滾**；`undo()` / `redo()` 皆以單調遞增版號記錄。

### 5. 內建標準元件與排版目錄

| 分類 | 內建 AUL 節點名稱 |
|---|---|
| **排版與容器** | `Window`、`Column`、`Row`、`Grid`、`Stack`、`Overlay`、`Box`、`Panel`、`Card`、`ScrollView`（`Scroll`）、`Splitter` |
| **按鈕與選擇控制項** | `Button`、`Checkbox`、`Toggle`、`RadioButton`、`ComboBox`、`ListBox`、`ColorPicker`、`FilePicker` |
| **文字與數值回饋** | `Text`、`Input`、`TextArea`、`Slider`、`Progress`、`Badge`、`Divider` |
| **桌面與資料檢視** | `MenuBar`、`Menu`、`ContextMenu`、`Toolbar`、`StatusBar`、`Tabs`（`TabGroup`/`Dock`）、`Dialog`（`Modal`/`Popup`）、`TreeView`、`TableView`（`Table`/`TreeTable`）、`PropertyGrid` |
| **資料視覺化** | `Chart`（時間序列折線圖）、`Donut`（環狀儀表） |
| **自訂擴充** | 透過 `App::register_widget("NodeCanvas", ...)`（`WidgetPaintProvider`）或 `LayoutRegistry` 註冊，**無需修改任何語法或核心程式碼** |

---

## 真實 BPE Token 效率實測驗證（`o200k_base` & `cl100k_base`）

不同於先前的位元組估計代理指標，以下所有數據皆透過 **`tiktoken-rs 0.12.1`** 實際執行 OpenAI 官方 BPE 分詞器（`o200k_base` 對應 GPT-4o / o 系列現代模型；`cl100k_base` 對應 GPT-4 世代基準），且每份 AUL 檔案皆經過真實編譯器驗證、每筆局部修補皆經由 `DocumentStore` 真實套用。

可隨時重現量測：

```powershell
. .\scripts\env.ps1
cargo run -p axiom-ui --example verify_tokens
```

原始 JSON 證據：[docs/evidence/m8/bpe_token_report.json](docs/evidence/m8/bpe_token_report.json) · 基準程式碼：[verify_tokens.rs](crates/axiom-ui/examples/verify_tokens.rs)。

### 1. 跨框架等價介面真實 BPE Token 比較（M9 語意壓縮 AUL vs 各主流方案）

| 介面情境 | **AUL M9**（`o200k` / `cl100k`） | **Slint**（`o200k` / `cl100k`） | **Rust `egui`**（`o200k` / `cl100k`） | **HTML + CSS**（`o200k` / `cl100k`） | **Canonical IR JSON**（`o200k` / `cl100k`） |
|---|---:|---:|---:|---:|---:|
| **設定對話框**（視窗、輸入框、開關、滑桿、下拉選單、雙按鈕、狀態列） | **121** / 116 *（12 行，431 B；較 M8.5 再省 14.8%）* | 308 / 302 *（AUL 省 **60.7%**）* | 346 / 344 *（AUL 省 **65.0%**）* | 399 / 398 *（AUL 省 **69.7%**）* | 833 / 824 *（AUL 省 **85.5%**）* |
| **工業 SCADA HMI 面板**（工具列、分頁、開關、E-STOP、滑桿、屬性表、折線圖、環狀表、告警表） | **290** / 286 *（21 行，940 B；較 M8.5 再省 21.6%）* | 602 / 599 *（AUL 省 **51.8%**）* | 753 / 753 *（AUL 省 **61.5%**）* | 969 / 971 *（AUL 省 **70.1%**）* | 2,035 / 2,017 *（AUL 省 **85.7%**）* |

### 2. 全部 9 個真實應用 `.aul` 實測數據（M9 語意壓縮 vs M8.5 與 Canonical IR JSON）

| 真實應用 `.aul` 原始檔 | 行數 | UTF-8 大小 | **M9 AUL（`o200k` / `cl100k`）** | 較 M8.5 節省 | 編譯後 IR JSON (`o200k`) | 相較 IR JSON 節省 |
|---|---:|---:|---:|---:|---:|---:|
| M8.3 `studio_editor.aul` | 44 | 1,950 B | **573** / 560 | **-26.7%** *（782 → 573）* | 3,977 | **-85.6%** |
| M8.3 `file_explorer.aul` | 32 | 1,597 B | **466** / 454 | **-19.5%** *（579 → 466）* | 2,921 | **-84.0%** |
| M8.3 `responsive_dashboard.aul` | 48 | 2,430 B | **745** / 739 | **-14.6%** *（872 → 745）* | 4,745 | **-84.3%** |
| M8.3 `aaa_game_ui.aul` | 62 | 3,359 B | **1,042** / 1,038 | **-18.6%** *（1,280 → 1,042）* | 7,256 | **-85.6%** |
| M8.4 `external/file-explorer` | 34 | 1,734 B | **504** / 492 | **-15.6%** *（597 → 504）* | 3,139 | **-83.9%** |
| M8.4 `external/text-editor` | 33 | 1,482 B | **424** / 417 | **-23.7%** *（556 → 424）* | 2,932 | **-85.5%** |
| M8.4 `external/hmi-monitor` | 58 | 2,947 B | **884** / 883 | **-21.4%** *（1,124 → 884）* | 6,290 | **-85.9%** |
| M8.4 `external/node-editor` | 31 | 1,356 B | **383** / 374 | **-22.5%** *（494 → 383）* | 2,646 | **-85.5%** |
| M8.4 `external/game-character-menu` | 62 | 3,538 B | **1,118** / 1,120 | **-17.8%** *（1,360 → 1,118）* | 7,351 | **-84.8%** |

> **設計哲學實證（Semantic Compression, not Character Compression）**：實測證明將可讀關鍵字壓縮成 1~2 字（`Button`→`B`、`Window`→`W`、`border`→`bd`）在 `studio_editor.aul` 上只省 **-1.9%** `o200k` tokens 卻徹底破壞可讀性（`Button` vs `B`、`width=80` vs `w=80`、`#ffffff` vs `#fff` 均為 **0 token 差異**）；反之 M9 透過完全可讀的語意壓縮（`scope=`、內建主題樣式、Schema 位置參數、`offset=`/`range=`、`with`），在不影響任何像素與行為的前提下將全部 9 個實戰應用的總量從 **7,644 降至 6,139 `o200k` tokens（平均再省 19.7%，Studio Editor 最高省 26.7%）**。

### 3. O(1) 原子局部修補與 1,000 節點 AI 代理往返成本實測

| UI 節點規模 | **實測局部 Patch（`o200k` / `cl100k`）** | 整檔重寫 AUL (`o200k`) | 整檔 IR JSON (`o200k`) | 相較整檔重寫 AUL 節省比例 |
|---:|---:|---:|---:|---:|
| `10` 個節點 | **15** / 15 *（38 B）* | 147 | 867 | **-89.80%** |
| `100` 個節點 | **15** / 15 *（39 B）* | 1,407 | 8,466 | **-98.93%** |
| `1,000` 個節點 | **15** / 15 *（40 B）* | 14,007 | 84,969 | **-99.89%** |
| `10,000` 個節點 | **16** / 16 *（41 B）* | 158,007 | 876,969 | **-99.99%** |

- **相對數值局部修補（`M9`）**：`patch rev=0:\n  #n500 w+=40` 僅耗費 **13 `o200k` tokens（27 B）**，較整檔重寫 1,000 節點 AUL（14,007 tokens）節省 **99.91%**。
- **1,000 節點 AI 代理「讀取 + 局部修改」完整往返**：使用分頁檢視 `AiInspector::tree(depth=2, limit=16)` + `inspect("n500")` + 原子 `patch`，總耗費僅 **629 `o200k` tokens**；相較讀取並整檔重寫 1,000 節點 AUL 所需的 **28,014 `o200k` tokens**，節省 **97.75%**。
- **誠實邊界聲明（`AI-02`）**：上述靜態 BPE Token 數值皆為精確可重現量測；至於跨多款真實 LLM API 的**端到端一次通過率（`pass@1`）與多輪除錯重試總成本**，仍誠實維持於 `CONFORMANCE.csv` 的 `AI-02` `Partial-native` 追蹤項目，未做任何未實測外推。

---

## 系統架構總覽

```text
AUL (.aul) / Typed Rust API / 原子 Patch
                    │
                    ▼
   AuthorDocument ─► Compiler ─► Canonical Typed IR
                    │
        UnifiedUiEngine（單一保留模式 Runtime）
   ├── 增量髒標記快取（閒置快取命中 / 純繪製更新跳過 Layout）
   ├── Keyed InstanceTree + ReactiveGraph + AnimationEngine + GestureArbiter
   ├── 34 種標準互動元件庫 + 自訂 WidgetPaintProvider 擴充介面
   ├── SkinDef 計算 + Layer / Mask / Filter / Transform / Clip / Overlay Z 序
   └── 即時 CoreAccessibleNode 語意樹 -> accesskit::TreeUpdate
                    │
        與後端無關的 Display List IR
                    │
      ┌─────────────┴──────────────┐
      ▼                            ▼
CPU 參考渲染器              原生 wgpu 24 GPU 渲染器
(sRGB & Linear 基準)       (cosmic-text + swash + naga WGSL + winit 0.30)
```

### Workspace Crate 分層

| Crate | 職責說明 | 禁止依賴（由 `check-deps.ps1` 自動驗證） |
|---|---|---|
| **`axiom-ui`** | **統一頂層 SDK 入口**：提供 `App`（獨立桌面）、`UiSession`（嵌入 `wgpu 24`）、`HeadlessApp`（CI 與 GPU 截圖測試），自動註冊全部標準元件與排版演算法 | `egui`、所有遊戲 crate |
| `axiom-ui-core` | Canonical Typed IR、Catalog 註冊表、`UnifiedUiEngine`、Keyed Reconciler、屬性層疊、響應式 DAG、動畫引擎、受限運算式/行為 VM、排版協議、2D 仿射命中、虛擬化、Display List IR | `wgpu`、`winit`、`egui`、`axiom-runtime`、所有遊戲 crate |
| `axiom-ui-authoring` | AUL 詞法/語法剖析器（含 `SourceSpan`）、Component/Style/`with` 展開、標準格式化器、原子屬性/結構 Patch Store（Undo/Redo）、作用域隔離持久化、有界 AI 檢視/Diff API | `wgpu`、`winit`、`egui`、所有遊戲 crate |
| `axiom-ui-render` | Display List 驗證器、CPU 參考渲染器、原生 `wgpu 24` GPU 渲染器（`cosmic-text 0.19` + `harfrust` + `swash` + `unicode-bidi` 文字排版、離屏圖層、遮罩、混合模式、漸層、九宮格、陰影、`naga` WGSL 材質、ExternalSurface、PNG 回讀） | `winit`、`egui`、所有遊戲 crate |
| `axiom-ui-platform` | `winit 0.30` 按需重繪（`ControlFlow::Wait`/`Poll`）、多視窗、滑鼠左中右鍵、2D 滾輪、完整鍵盤快捷鍵、系統游標、OS 檔案拖放、Surface 錯誤恢復、即時 `FrameMetrics`、`arboard` 剪貼簿、`rfd 0.18` 原生檔案對話框、`accesskit` 橋接 | `egui`、所有遊戲 crate |
| `axiom-ui-widgets` | 34 種標準互動元件實作（`standard_widgets.rs`）、Docking 工作區序列化、虛擬化清單、自訂排版（`RadialLayout` / `PathLayout`）與 5 套宣告式皮膚 | `egui`、所有遊戲 crate |
| `axiom-ui-axiom-adapter` | Axiom 遊戲引擎 `ui.document` v1/v2 轉譯配接層、`RuntimeCommand` 匯流排、`observe.ui_layout` 投影與 `egui` 共存回退機制（人類視覺驗收通過前保留 `egui`） | 禁止硬依賴 `axiom-runtime`、`fps`、`rts`、`action`、`combat` |

---

## 建置與驗證（Windows PowerShell）

```powershell
# 載入工作區工具鏈與 D 槽 Cargo 快取
. .\scripts\env.ps1

# 驗證 ARCH-01 依賴邊界（全部 7 個 crate，0 禁止依賴）
.\scripts\check-deps.ps1

# 嚴格 Clippy 與全工作區 50 項一致性測試（含外部 5 大獨立 App 共 55 項測試）
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 執行真實 BPE Token 效率驗證（tiktoken-rs）
cargo run -p axiom-ui --example verify_tokens

# 啟動旗艦 AUL 驅動獨立桌面 Studio Editor
cargo run -p axiom-ui --example standalone_app
```

---

## M8.3 AUL 驅動展示畫面（零手寫 DisplayList）

以下 4 個畫面完全由 32–61 行 `.aul` 搭配標準元件庫撰寫，並於真實硬體 `wgpu 24` 渲染輸出（`crates/axiom-ui/examples/aul/`）：

| 展示項目 | AUL 原始檔 | 硬體 GPU 實拍輸出 |
|---|---|---|
| **Studio Editor（44 行 M9 AUL · 573 `o200k` tokens · 透明 ViewportHole 3D 場景合成）** | [studio_editor.aul](crates/axiom-ui/examples/aul/studio_editor.aul) | ![M8 Studio Editor](docs/evidence/m8/m8_aul_studio_editor.png) |
| **10 萬筆虛擬檔案總管（32 行 M9 AUL · 466 `o200k` tokens · 快取排序 · Modal）** | [file_explorer.aul](crates/axiom-ui/examples/aul/file_explorer.aul) | ![M8 File Explorer](docs/evidence/m8/m8_aul_file_explorer.png) |
| **響應式分析儀表板（48 行 M9 AUL · 745 `o200k` tokens · 座標軸與警戒線）** | [responsive_dashboard.aul](crates/axiom-ui/examples/aul/responsive_dashboard.aul) | ![M8 Dashboard](docs/evidence/m8/m8_aul_responsive_dashboard.png) |
| **AAA 遊戲裝備介面（62 行 M9 AUL · 1,042 `o200k` tokens · 戰戟轉盤 · WGSL · 輪盤）** | [aaa_game_ui.aul](crates/axiom-ui/examples/aul/aaa_game_ui.aul) | ![M8 AAA Game UI](docs/evidence/m8/m8_aul_aaa_game_ui.png) |

## M8.4 / M8.5 / M9 五個外部獨立自足性驗證專案（`D:\Axiom_UI_Samples`）

於完全獨立的外部 Cargo workspace 開發，**只依賴 `axiom-ui`**（`398` 個套件、0 遊戲引擎依賴、0 `egui` 依賴、0 Clippy 警告，全部 5 個互動與 GPU 測試通過；詳見 [docs/M8-SELF-SUFFICIENCY-REPORT.md](docs/M8-SELF-SUFFICIENCY-REPORT.md)）：

| 外部獨立應用程式 | M9 AUL 規模（`o200k` tokens） | 硬體 `wgpu 24` 實拍輸出 |
|---|---|---|
| **1. 檔案總管**（TreeView、實體磁碟掛載/建資料夾/更名、2,000+ 列 TableView、中文重新命名、ContextMenu） | 34 行（`504` tokens） | ![External File Explorer](docs/evidence/m8_samples/01_file_explorer.png) |
| **2. 程式碼與文字編輯器**（真實磁碟讀寫、依標準路徑隔離 Undo/Redo、自動換行、語法著色、搜尋高亮、中日文 + Emoji 🚀） | 33 行（`424` tokens） | ![External Text Editor](docs/evidence/m8_samples/02_text_editor.png) |
| **3. 工業機器人 SCADA HMI**（節流 60 Hz 節拍、零重排遙測更新、強制聯鎖防護、含門檻線圖表、隔離紅色 E-STOP） | 58 行（`884` tokens） | ![External HMI Monitor](docs/evidence/m8_samples/03_hmi_monitor.png) |
| **4. 節點式視覺編輯器**（自動 Fit Graph 置中、指標接孔拖線、型別接孔、唯讀 PropertyGrid + `NodeCanvas`） | 31 行（`383` tokens） | ![External Node Editor](docs/evidence/m8_samples/04_node_editor.png) |
| **5. AAA 遊戲角色選單**（3D 星界魔導書與黃金星盤、自訂 WGSL `astral_aura`、圓形遮罩、斜角多邊形命中、同步符文輪盤） | 62 行（`1,118` tokens） | ![External Game Character Menu](docs/evidence/m8_samples/05_game_character_menu.png) |

## 早期里程碑視覺證據（M3–M7）

| 里程碑與驗證切片 | 實拍 GPU 輸出 |
|---|---|
| **M3 · 核心渲染原語與 5 套皮膚（`REND-02..07`）** | ![M3 Render Fixtures](docs/evidence/m3/m3_render_fixtures_gpu.png) |
| **M5 · 5 套主題視覺藝廊（`VIS-01`）** | ![M5 Visual Gallery](docs/evidence/m5/m5_visual_gallery_gpu.png) |
| **M6 · 零改核心之未知擴充控制項（`CurveEditor` + `RadialColorPicker`，`INT-02`）** | ![M6 Unseen Extensions](docs/evidence/m6/m6_unseen_extensions_gpu.png) |
| **M7 · Axiom 遊戲引擎 `axiom-town` v2 `ui.document` 轉譯實拍（`INT-01`）** | ![M7 Axiom ui.document](docs/evidence/m7/m7_axiom_uidoc_gpu.png) |

---

## M8.5 Codex 缺陷修復、複審與剩餘發布門檻

我們已完成 M8 後 Codex（`gpt-6.2-sol`，`high`）對抗式審查（[docs/CODEX-M8-REVIEW.md](docs/CODEX-M8-REVIEW.md)）所列全部缺陷的修復，並透過獨立複審（[docs/CODEX-M8.5-REREVIEW.md](docs/CODEX-M8.5-REREVIEW.md)）補齊複審追出的每一個剩餘邊界漏洞：

- **全部 3 項 P0 缺陷已完全修復並加上回歸測試**：
  1. **跨元件放開誤觸（`FIXED`）**：`UnifiedUiEngine` 依 `(surface_id, pointer_id, button)` 記錄按下鏈；`Button` 與預設 `-> action` 均嚴格要求 `press_matched`，視窗失焦自動取消按下、捕捉、手勢與 IME 組字（已由 `m8_sdk_conformance.rs` 與 HMI `Reset Fault -> E-STOP` 測試覆蓋）。
  2. **外部文字編輯器存檔完整性與跨檔 Undo 隔離（`FIXED`）**：改採真實 `std::fs::write`/`read_to_string` 磁碟讀寫（啟動時優先回讀磁碟既有檔案不覆蓋前次心血）；`doc_id` 改綁標準檔案路徑，確保**即使在同一分頁另開 B 檔**或切換分頁按 `Ctrl+Z` 也絕不污染 B 檔；開檔失敗回報 `OPEN ERR` 且保留原存檔路徑；寫檔失敗回報 `SAVE ERR` 絕不顯示假 `SAVED`。
  3. **`FontSystem::cursor_x_for_byte()` 自鎖（`FIXED`）**：直接沿用已持鎖的字型引擎做前綴塑形，絕不重入 `Mutex`；已覆蓋控制字元、CJK、Emoji、雙向文字與超界位移回歸測試。
- **全部 4 項 P1 SDK 缺口全面強化**：
  - **真實塑形文字量測**：`Input`/`TextArea` 游標、點擊命中與 IME 候選窗位置（`ime_cursor_area_measured`）、`TabGroup` 分頁寬度、以及單行尾端省略裁切 `FilePicker` 全面共用 `cosmic-text`（`TextMeasurer`）。
  - **零複製響應式管線與 10 萬列排序快取**：新增 `ReactiveGraph::revision()` 跳過無變更的 `evaluate_all()`、捲動與固定尺寸 60 Hz 遙測走純繪製快速路徑跳過 Layout、事件分派以 `O(1)` `std::mem::take` 消除 10 萬列複製、`TableView` 快取排序索引並支援比例欄寬/數值靠右/嚴重度徽章、`PropertyGrid` 支援 `readonly=true` 與行內布林/文字編輯。
  - **多視窗隔離與原生 `accesskit_winit 0.23.1`**：每視窗獨立 `UnifiedUiEngine` 並由 `CommandCtx::set` 即時同步狀態、每視窗獨立 IME 提交（`on_ime_commit_on_surface`）、AccessKit 節點宣告支援動作（`Focus`/`Click`/`SetValue`），且 `SetValue` 先聚焦目標節點再寫入。
  - **非靜默契約診斷與節流節拍**：提供 `ContractDiagnostic`、`strict_contracts(true)`、非靜默 `runtime_errors()`（含未註冊指令、被拒寫入的 `request_write`、渲染錯誤）、`on_tick_hz(hz, ...)` 搭配 `ControlFlow::WaitUntil` 與真實間隔累加器，並於 HMI 強制執行 `Interlock` 運轉防護。
- **全部 9 張 GPU 截圖視覺打磨完成**：修正全元件光學垂直置中（消除雙重基線偏移）、透明 `ViewportHole` 實景 3D 合成、512px 星隕戰戟與 3D 星界魔導書星盤轉盤、外部檔案總管實體磁碟 `mkdir`/`rename`、誠實的 `-0.4s` HMI 座標軸、Node Editor 自動 `Fit Graph` 與接孔直拖連線。
- **誠實記錄的剩餘正式版門檻**：Windows / Linux / macOS 實體桌面 IME 與螢幕報讀器人工 QA（`DESK-02`/`DESK-03`）、多款真實 LLM API 一次通過率實測（`AI-02`）、GPU 硬體時間戳記查詢（`PERF-02`）、人類視覺評分簽核（`VIS-01`）、即時 3D 引擎相機串接（`VIS-03`）與 `D:\rust_learn` 功能旗標整合（`INT-01`）。

---

## Release 模式實測效能數據（M6）

測試環境：`release` 組態、`rustc 1.99.1`、`NVIDIA GeForce MX150` Vulkan，每情境執行 600 幀，行程峰值工作集記憶體 `269.62 MiB`（原始 JSON 見 [perf_release_report.json](docs/evidence/m6/perf_release_report.json)）：

| 基準測試情境 | 中位數 | p95 | p99 | 關鍵計數器 |
|---|---:|---:|---:|---|
| Studio Editor `1920×1080` GPU 編碼送出（CPU） | `2.544 ms` | `4.469 ms` | `5.699 ms` | `46` draw calls、`2,716` 三角形、`0 B` 離屏記憶體 |
| Studio Editor `1920×1080` CPU + `device.poll(Wait)` | `3.405 ms` | `5.540 ms` | `8.066 ms` | 含每幀完整等待 GPU 佇列排空 |
| `10,000` 掛載節點 @ 120 Hz 局部增量更新 | `0.003 ms` | `0.003 ms` | `0.012 ms` | `O(\|dirty\|)` 走訪、`0` 無關兄弟節點重排（`PERF-01`） |
| `1,000` 個並發動畫（持續運作 600 幀） | `0.023 ms` | `0.030 ms` | `0.041 ms` | 第 600 幀仍有 `1,000 / 1,000` 活躍動畫 |
| `100,000` 列虛擬化列表捲動 | `0.007 ms` | `0.008 ms` | `0.017 ms` | 最大保留掛載列數 `26` 列（`VIRT-01`） |

> **透明度聲明**：GPU 硬體 render-pass 時間戳記查詢回讀（`PERF-02`）、多款真實 LLM API 一次通過率實測（`AI-02`）、真實 OS 桌面中文 IME 與螢幕報讀器實機 QA（`DESK-02`/`DESK-03`）、人類視覺評分簽核（`VIS-01`）、即時 3D 引擎相機串接（`VIS-03`）與 `D:\rust_learn` 功能旗標整合（`INT-01`），目前均明確標示為 `Partial-native`，絕不將未實測項目標為完成。

---

## 文件索引與驗收矩陣

- **English README**: [README.md](README.md)
- **快速入門與 SDK 指南**: [docs/QUICKSTART.md](docs/QUICKSTART.md)
- **M8 後 Codex 對抗式審查報告**: [docs/CODEX-M8-REVIEW.md](docs/CODEX-M8-REVIEW.md)
- **M8.5 獨立 Codex 複審報告**: [docs/CODEX-M8.5-REREVIEW.md](docs/CODEX-M8.5-REREVIEW.md)
- **真實 BPE Token 效率實測報告 JSON**: [docs/evidence/m8/bpe_token_report.json](docs/evidence/m8/bpe_token_report.json)
- **M8 五大外部專案自足性報告**: [docs/M8-SELF-SUFFICIENCY-REPORT.md](docs/M8-SELF-SUFFICIENCY-REPORT.md)
- **完整技術規格書**: [docs/research/axiom-ui/SPECIFICATION.md](docs/research/axiom-ui/SPECIFICATION.md)
- **48 項驗收矩陣**: [docs/research/axiom-ui/CONFORMANCE.csv](docs/research/axiom-ui/CONFORMANCE.csv)（**40 / 48 `Native-pass`**、**8 / 48 `Partial-native`**）
- **M0 儲存庫盤點與整合方案**: [docs/M0-AUDIT.md](docs/M0-AUDIT.md)
- **Axiom 引擎遷移與 `egui` 共存指南**: [docs/MIGRATION-GUIDE.md](docs/MIGRATION-GUIDE.md)
- **架構決策紀錄（ADR）**: [docs/adr/](docs/adr/)
- **工程開發日誌**: [WORKLOG.md](WORKLOG.md)
- **授權條款**: [LICENSE](LICENSE)（MIT）
