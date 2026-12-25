# Axiom UI 設計與 AI Token 效率最大化指引

> **適用對象**：所有接手開發或擴充 `Axiom_UI`（新增控制項、屬性、排版、渲染功能或 AUL 語法）以及使用 Axiom UI 開發應用程式的 AI Agent 與工程師。
>
> **目標**：確保後續每一次擴充都嚴格遵守 Axiom UI 的核心原則——**AI-first、Token 效率最大化、保留模式（Retained Mode）、通用且引擎無關**——不會因加上新功能而破壞架構邊界、拉高 AI Token 成本或偏離設計方向。

---

## 一、核心哲學：語意壓縮，而非字元壓縮（Semantic Compression, not Character Compression）

最佳化目標永遠是 **AI 完成整個 UI 開發任務的總 Token 成本**，而不是原始檔字元數：

$$T_{\text{total}} = T_{\text{schema}} + T_{\text{context}} + T_{\text{query}} + T_{\text{generation}} + T_{\text{repair}} + T_{\text{verification}}$$

- **保留自然且單 Token 的語意名稱**：常見 BPE Tokenizer 本身就能以極少 Token 編碼 `Button`、`Column`、`Row`、`TreeView`、`TileGrid`、`Splitter`、`Dock`、`width`、`background`。**禁止**把關鍵字硬縮成難懂的單字母代碼（`B`、`C`、`PG`）、數字對照表（`12(31,42)`）或 Base64／二進位 AUL——省下的一點輸出字元會立刻被更長的規格提示詞、查詢成本與錯誤修復成本反噬。
- **語言與傳輸格式嚴格分離**：
  ```text
  人類 / AI Agent
        ↕
  AUL（.aul）              — 以語意清晰與 Token 效率為導向的宣告與局部修補格式
        ↕
  Canonical Typed UI IR    — 強型別、標準化、可驗證、可無損雙向轉換的中介表示
        ↕
  UnifiedUiEngine / GPU    — 保留模式執行期、零複製快取、wgpu 24 / CPU 參考渲染器
  ```
- **壓縮「重複的語意」，絕不壓縮「承載語意的文字」**：消除重複的資料路徑前綴、制式尺寸、重複色碼與整檔重寫。

---

## 二、Token 效率七層級架構（新增功能的設計優先順序）

設計任何新控制項、屬性或語法能力時，務必由 **L7 往下到 L1** 依序落實：

| 層級 | 方法 | 新增功能時的必要實作規範 |
|---|---|---|
| **L7（最高報酬）** | **局部查詢、檢視與 Patch** | 所有可互動／可編輯元件都必須支援穩定 `#id`（或確定性 `bind:<path>`）、`AiInspector` 與 `patch`，讓 Agent 只改 2 行而非重寫整份 200 行文件。 |
| **L6** | **資料驅動與重複結構壓縮** | 優先採用結構化清單綁定（`items=@assets`、`rows=@rows`、`menu_items=@menu`）、`for`/`repeat` 與 `with <Prefix>:`，避免手寫大量重複子節點。 |
| **L5** | **可重用 `component`、`style`、`behavior`、`skin`** | 重複出現的領域排版（如檢視器卡片、工具列、HUD 血條）必須封裝為元件／樣式／外觀；**絕不**把特定 App 或遊戲專屬語法硬寫進 AUL 核心文法。 |
| **L4** | **Theme 預設值與內稟尺寸量測** | 每個新控制項必須從 `WidgetPalette::for_theme(ctx.theme)` 取得合理預設色與外框，並實作 `preferred_size` / `preferred_size_measured`，讓使用者在一般情境下能省略 `w=`、`h=`、`bg=`、`color=`、`radius=`、`pad=`。 |
| **L3** | **資料作用域與簡潔識別** | 支援 `scope=<前綴>` 內相對綁定（`@field`、`<-> field`）與根路徑跳脫（`@/system.fps`）。ID 不重複寫型別前綴（用 `#play` 而非 `#btn_play`），唯一 `<-> path` 自動推導確定性身份。 |
| **L2** | **Schema 驅動位置參數與實測簡寫** | 凡是有主要文字／清單／資料屬性的新元件，**必須**於 `Catalog` 宣告 `positional_prop`（如 `TileGrid @assets`、`Tabs "A|B"`、`ComboBox "X|Y"`）。屬性別名（`w`、`h`、`bg`、`pad`）與複合簡寫（`offset=x,y`、`range=a..b`）於編譯期正規化為 Canonical IR。 |
| **L1（切勿過度最佳化）** | **微幅字元縮短** | 絕不為了省 1～2 個字元而犧牲可讀性或降低 AI 首次生成成功率。 |

### 「單行宣告」體檢標準

任何新控制項在合併前，先寫出 AI Agent 實際在 AUL 中會怎麼呼叫它：

- **良好範例（低 Token、自解釋、主題預設完整）：**
  ```aul
  TileGrid #assets @browser.items <-> browser.selected tile_w=92 tile_h=104 context_menu="asset_menu" -> open_asset
  ```
- **反面範例（高 Token、脆弱、低階耦合）：**
  - 要求呼叫端自行手組 `DisplayCmd::DrawGeometry` / `DrawGlyphRun`、手算像素點擊座標、每個項目重複填色碼，或得傳 6 個必填屬性才畫得出正常控制項。

---

## 三、不可破壞的架構邊界與工程不變量

1. **零遊戲引擎與零 `egui` 依賴（`ARCH-01`）**
   - `axiom-ui-core`、`axiom-ui-authoring`、`axiom-ui-render`、`axiom-ui-platform`、`axiom-ui-widgets`、`axiom-ui` 永遠不得依賴任何遊戲引擎或 `egui`。
   - 每次修改必跑 `.\scripts\check-deps.ps1` 與 `cargo clippy -p axiom-ui --no-default-features -- -D warnings`。
   - 輕量嵌入／無頭模式（`default-features = false`）在沒有 `winit`、`rfd`、`arboard` 時仍必須維持完整可用（含內嵌 IME、Tooltip、跨 session 拖放與 `UiSession::encode_to_view`）。

2. **單一統一保留模式管線——禁止「展示繞道」**
   - 所有介面能力都必須走完 `AUL -> Compiler -> Canonical IR -> UnifiedUiEngine -> WidgetPaintProvider / SkinDef -> DisplayList -> GPU/CPU 渲染器`。
   - 禁止用純 Rust 手組 `DisplayList` 來假裝框架已具備該能力。一般 UI 一律透過 AUL 與標準控制項組合；僅限真正的專屬畫布（曲線編輯器、節點圖、自訂圖表）才透過 `WidgetPaintProvider` 發出低階繪圖指令。

3. **核心擴充掛鉤必須元件無關且向後相容**
   - `axiom-ui-core` 與 `axiom-ui-render` 只提供**通用機制**，不得隨意硬編碼新控制項名稱。
   - 若控制項需要引擎新能力，請在 `WidgetPaintProvider` 上新增**最小、可重用且附預設實作的 trait 方法**，例如：
     - `layout_children_override`（容器配置子槽位與隱藏非作用中分頁）
     - `composite_child_layers_ctx`（依 Z-order 合成外框與子樹並同步命中順序）
     - `on_props_sync`（同步外部屬性更新與元件內部快取狀態）
     - `emit_display_cmds_with_textures`（取得已註冊貼圖的真實紋素尺寸）
   - **禁止破壞外部結構體字面值相容性**（如 `WidgetPaintCtx`、`DisplayCmd::DrawImage` 等外部專案與自訂控制項直接使用的公開型別）；一律以預設方法或新 API 擴充。

4. **排版、繪製、命中測試與狀態的單一權威來源**
   - **捲動座標對齊**：表面空間輸入（`pointer_event_ex`、`wheel_event`、`doubleclick`）、`parent_rect` 與根層級覆蓋層（`overlay_hit_shape`、`emit_overlay_cmds_ctx`）都必須一致採用 `screen_rect`，確保位於捲動後 `ScrollView` 內的元件點選與繪製 1:1 對齊。
   - **可見性規則一致**：`visible_rect`、`hit_test_query`、`accessibility_tree`、`cycle_focus` 與覆蓋層鍵盤路由（`active_open_context_menu`）必須共用同一套可見性判定（`is_node_effectively_hidden`、`hidden_override_nodes`、`visible=false`）。
   - **單一權威選取與綁定模型**：每個有狀態的控制項只維護**一套權威選取／狀態表示**，並將「外部最後觀測到的屬性」與「本地互動修改」分開追蹤（搭配 `on_props_sync`），確保單向綁定（`prop=@path`）既保留本地互動，又不會在外部 `A -> B -> A` 還原時復活舊狀態。
   - **焦點還原精確化**：開啟暫時性覆蓋層（`ContextMenu` / `Popup`）時必須區分「原本無焦點（`Some(None)`）」與「原本有焦點（`Some(Some(id))`）」，關閉時準確還原或清除焦點。

5. **保留模式效能與安全不變量**
   - **閒置幀零複製**：絕不破壞 `resolve_frame_ref` 快取命中與 `needs_repaint()` 休眠機制（無變化時進入 `ControlFlow::Wait`）。
   - **大型清單零複製**：維護 `borrowed_list_props` 與增量串列 API（`push_list_item`、`extend_list`、`splice_list`、`remove_list_item`）；禁止在 `set_state` 或每幀解析中提前複製大型 `TypedValue::List` 到 `resolved_props`。
   - **保留前幀比對快照**：即時預同步（`sync_bound_resolved_prop`）必須把同步前原值記錄在 `synced_prop_backups`，確保 `resolve_frame_ref` 的 `layout_relevant_props_changed` 與 transition 偵測完全正確。
   - **1D / 2D 虛擬化**：清單、表格、樹狀圖與圖塊格（`TileGrid`）的繪製與命中都必須維持 $O(\text{可視項目數})$。
   - **極小視口與幾何安全**：禁止在極小矩形上出現 `clamp(min, max)` 且 `min > max` 導致當機（`G-68`）；計算 `fit="contain"` / `fit="cover"` 時必須使用真實正長寬比，不可用武斷上下限造成畫面拉伸。
   - **GPU 與 CPU 參考渲染器一致**：所有 `DisplayCmd`（包含正規化 `[0..1]` UV 與 nine-slice 紋素座標）在 `AxiomWgpuRenderer` 與 `CpuReferenceRenderer` 的結果必須完全一致。

---

## 四、Agent 新增功能前／交付前檢查清單

任何新功能或修正交付前，必須逐項確認：

1. **Catalog 與 Schema**：已在 `axiom-ui-core/src/catalog.rs` 註冊新 `NodeKindSpec`（含 `positional_prop`、`default_role`）與 `PropertySpec`（標準名稱、簡寫別名、`ValueType`、預設值、`DirtyFlags`）。
2. **Canonical IR 與格式化器**：新 AUL 語法可正確編譯為 Canonical IR、透過 `formatter.rs` 無損往返格式化，且錯誤輸入能回報精確 `SourceSpan`。
3. **控制項完整度**：具備 `preferred_size_measured`、主題調色盤、鍵盤導覽、無障礙角色、游標圖示、極小視口防呆與單一權威選取／狀態邏輯。
4. **零破壞性相容**：現有所有 `WidgetPaintProvider` 實作（包含外部獨立專案 `Axiom_UI_Samples` 的自訂控制項）與 `DisplayCmd` 呼叫端都能零修改通過編譯。
5. **三模式一致**：在 `App::run`、嵌入模式 `UiSession`（`default-features = false`）與 `HeadlessApp` 行為完全一致。
6. **以實測數據驗證，絕不憑空宣稱**：
   - `.\scripts\check-deps.ps1`（0 違規依賴）。
   - `cargo fmt --all`。
   - `cargo clippy --workspace --all-targets --offline -- -D warnings` 與 `cargo clippy -p axiom-ui --no-default-features --offline -- -D warnings`。
   - `cargo test --workspace --offline`（並補齊新邊界條件的回歸測試）。
   - `cargo run -p axiom-ui --example standalone_app --offline -- --smoke 3`。
   - 驗證獨立範例專案 `Axiom_UI_Samples` 的 Clippy 與全套測試。
   - 若調整 AUL 語法或 Token 壓縮機制，必須執行 `cargo run -p axiom-ui-authoring --example token_benchmark --offline` 取得真實 Tokenizer 實測數據，禁止未量測即宣稱省 Token。

---

## 五、相關核心文件

- [README.zh-TW.md](../README.zh-TW.md) / [README.md](../README.md) — SDK 快速開始、AUL 語法完整說明、實測 Token 數據與 GPU 渲染展示。
- [docs/QUICKSTART.md](QUICKSTART.md) — Standalone、Embedded（`wgpu 24`）、Headless 與自訂 `WidgetPaintProvider` 教學。
- [docs/adr/ADR-0001-0012-architecture-principles.md](adr/ADR-0001-0012-architecture-principles.md) — 核心架構決策紀錄（ADR）。
- [docs/research/axiom-ui/SPECIFICATION.md](research/axiom-ui/SPECIFICATION.md) 與 [CONFORMANCE.csv](research/axiom-ui/CONFORMANCE.csv) — 正式規格書與 48 項驗收矩陣。
- [WORKLOG.md](../WORKLOG.md) — 各里程碑工程紀錄與實測驗證數據。
