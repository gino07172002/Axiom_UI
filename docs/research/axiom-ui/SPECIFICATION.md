# Axiom UI — 預規格書與正式開發契約

**版本：1.0-pre（研究交接版）｜日期：2026-12-16｜狀態：架構原則可定案，API 與原生實作待驗收**

適用專案：`gino07172002/axiom-game-engine`。本文件供 Codex／AI agent 與人類維護者共同使用。以繁體中文說明設計，使用英文識別名稱與 Rust 型別名稱以利工程實作。

> 本文件的 MUST／應／不得為正式需求；SHOULD／建議為預設方向；MAY／可為選配。標註「參考已驗證」表示 JavaScript/瀏覽器原型的實驗證據，不表示原生 Rust 功能已完成。標註「待驗收」表示專案必須完成實作和測試。語法示例為目標草案，不保證任一研究 Parser 全部接受。不得將本文件的預規格版本視為引擎 v1.0 已發布。

## 0. 給開發 Agent 的執行摘要

1. 先讀本文件、`CONFORMANCE.csv`、`README.md`、各研究包內的設計契約與測試。重新檢查當前 Git HEAD、Cargo workspace、UI document、egui 整合、ACL、Renderer、Input 與插件介面；記錄 commit SHA 和現況差異。本研究未重新 clone 或修改 repository。
2. 建立獨立、可被 Editor、Game Runtime、一般桌面程式共用的 retained UI framework；不得依賴 FPS、RTS、Combat、遊戲規則或 Editor 特定資料結構。由 host adapter 注入模型、命令、視窗、RenderTexture。
3. 先落地統一 Typed IR、語法及參考測試，再建原生 Render backend 的最小垂直切片。不要逐行翻譯任何單一 JS 原型；五版研究是不同的實驗切片，並非已整合引擎。
4. 保留 egui 與既有 `ui.document` 相容路徑；逐步遷移。以可操作的 Editor、獨立桌面程式、CSS-style Dashboard、AAA-style 遊戲 UI 作為產品驗收。禁止為 showcase 硬編碼核心功能。
5. 每階段提交 ADR、可重現測試、截圖、效能資料、未完成清單。未通過 gate 不得自稱完成。可以針對證據修訂 tentative 設計，但變更需記錄原因、相容性、測試及替代方案。

## 1. 前因後果與問題定義

### 1.1 為何不是繼續使用 egui？

先前 Axiom repository 審查發現 Editor 與 Game UI 主要依賴 egui，遊戲 UI 已經有 `ui.document`、資料綁定與操作指令封裝。當時檢視的 `crates/axiom-runtime/Cargo.toml` 使用 egui 0.31、wgpu 24、winit 0.30；版本僅為前次審查快照，正式開發前須重新確認。使用者對 egui 預設介面的不滿並非缺少深色主題，而是視覺及操作容易呈現原型／Flash 小遊戲感，尤其編輯器缺乏 Unity、Qt 等專業工具的精密排版、高資訊密度與視窗操作質感。

Immediate mode 並不必然造成卡通外觀；問題也涉及控制項預設樣式、排版、字體、控制行為、佈局管理與 AI 的使用方式。因此不能只換一套配色、增加圓角或重製 Widget Gallery；必須驗證外觀與行為能真正分離，且支援完整的桌面互動能力。

### 1.2 三個同等重要的產品目標

| 領域 | 參考 | 要取得的能力 |
|---|---|---|
| 傳統桌面 | Qt Widgets、WPF、Unity Editor、Blender | 高密度排版、精細文字、Dock、選單、樹、表格、屬性編輯、快捷鍵、視窗管理 |
| 現代 Web | CSS、HTML、QML、Slint | 宣告式、資料綁定、Flex/Grid、響應式、樣式及元件重用、任意版面 |
| 現代遊戲 | Unity UI Toolkit／UMG、RmlUi、動漫與圖像化 AAA UI | 不規則形狀、Mask、材質、發光、動態特效、動畫、RenderTexture、世界空間 UI |

三者必須共用核心，不得建立 Desktop／Web／Game 三套彼此不相容的 Runtime。允許各自具有不同的 Theme、Widget catalog 與 host integration。一般桌面程式需能獨立啟動而不載入遊戲 Runtime。

### 1.3 AI-first 的額外約束

現代 CSS／HTML 及 Rust Builder 常因重複結構、屬性名稱、Selector 與上下文檢索消耗大量 Token。需要保留 CSS 的表現能力，而非照搬冗長的語法。AI 必須能查詢、局部修改、測試、解釋與回退 UI，不必反覆讀取完整原始碼或重新編譯引擎。核心目標是完成正確任務的總成本，而不是單純追求短字串。

### 1.4 參考設計及取捨

- Pug、Ren'Py Screen Language：縮排式樹、簡潔結構與遊戲 UI；OpenUI Lang、A2UI Express：位置參數、catalog、AI 輸出格式與 canonical protocol 分離。
- QML、Slint：型別、反應式 Binding、宣告式元件；WPF：Control Template；Tailwind：常見樣式簡寫；RmlUi、Unreal：遊戲材質／特效；Unity UI Toolkit：共用 Editor 與 Runtime UI。
- 不採完整瀏覽器相容性為目標，不採 Chromium、Electron、WebView 作正式 UI backend；不將每個控制項都硬編碼成 Rust 類別。自研框架，但可使用成熟的 winit、wgpu、Taffy、cosmic-text、glyphon、AccessKit 等演算法或平台函式庫。版本相容性由正式專案審核，不可因 UI 隨意升級整個 GPU stack。
- 相關研究入口（供專案復核，非本次新查證）：https://pugjs.org/language/tags.html 、https://www.renpy.org/doc/html/screens.html 、https://doc.qt.io/qt-6/qtqml-syntax-propertybinding.html 、https://docs.slint.dev/ 、https://www.openui.com/docs/openui-lang 、https://developers.googleblog.com/fast-reliable-a2ui/ 、https://mikke89.github.io/RmlUiDoc/ 。

## 2. 研究歷程、證據與限制

所有早期資料保存在 `research/` 的 ZIP；解壓後閱讀其中 README、設計契約、原始碼、測試與截圖。最後一輪位於 `final_lab/`。本次重新執行 v0.2 核心測試、v0.3 19 項核心測試、v0.4 21 項核心測試與 516 組等價檢查，均通過；早期瀏覽器截圖與紀錄為原先實驗證據，未在本次全部重跑。

| 版本 | 研究問題 | 已有證據 | 不能據此宣稱 |
|---|---|---|---|
| v0.1 | 縮排語法能否呈現三類視覺、降低描述成本？ | Editor、Dashboard、Game 可操作；按鈕 Normal/Hover/Pressed 與 CSS 截圖一致；代理 BPE 2178 vs JSON 4490 | Rust 渲染、GPT Token、完整 CSS 支援 |
| v0.2 | 元件重用、型別與局部交易是否成立？ | 三個 1280×753 畫面共 2,891,520 像素與前版零差異；Component、with、Style、Patch、Undo、過期 revision 拒絕 | 完整型別系統、持久化、Retained Runtime |
| v0.3 | 複雜情境是否要求不同核心？ | 19 核心＋6 瀏覽器檢查（含無錯誤）；Graph、Timeline、非矩形 hit、100k 固定高度列表、結構交易 | OS 視窗、變高虛擬化、完整合成與多指手勢 |
| v0.4 | 可否不新增專用 Widget 程式碼而組合控制項？ | 7 個控制項；21 核心、10 瀏覽器檢查、516 組共用 Behavior 等價；自訂第 8 個 Widget | 真正 Dock、完整 Tree／ColorPicker、IME、完整行為競爭 |
| v0.5 | 同一 Control 是否能換整個視覺與操作座標？繪圖 IR 能否獨立驗證？ | 5 Skin、105 個取樣輸入值、12 核心與 9 瀏覽器檢查；5 類像素測試，重用 v0.3 Identity／hit 與 v0.4 Expression | 全部版本整合、任意 Skin 語法、完整 GPU Renderer、螢幕閱讀器 |

### 2.1 最後一輪 v0.5 的實際研究

`final_lab/skins.json` 以資料定義 Classic、Studio、Modern、Arcane、Graphic 五種 Skin，沒有 per-skin JS handler。前 3 種為水平調整，Arcane 為圓弧調整＋斜角按鈕，Graphic 為垂直調整＋不規則按鈕。它們共用 `ControlPair` 的 count、value、focus、capture、Activate／Adjust 行為。Skin 可切換而保留語意 Control identity 與 state object。切換前驗證必須提供相容的語意槽；切換中的舊手勢取消，不回滾已提交的數值；失敗的驗證保留原 Skin、狀態、capture。非矩形角落不應因矩形包圍盒而誤觸。鍵盤動作按語意角色路由，不因畫法改變。

`final_lab/core.js` 將皮膚運算式解析成獨立的 Display List。`render.js` 只理解繪圖指令，不認識 Widget 名稱。Canvas 參考渲染器驗證以下五個效果：

| Fixture | 驗證方法與結果 |
|---|---|
| groupAlpha | 紅色不透明子圖重疊後，整組 opacity=.5 疊於白底；重疊及未重疊內點均約 [255,127,127,255]，通過。逐 child alpha 會錯誤變深。 |
| nestedClip | 兩層裁切及平移，內點藍色、外點白色，通過。 |
| mask | 圓形 alpha mask 之內金色，之外保留背景，通過。 |
| multiply | [255,128,128] 與 [128,255,255] 的 sRGB multiply 內點約 [128,128,128]，背景保持原色，通過。 |
| gradient | 檢查首末端取樣顏色，通過；尚未全像素驗證任意色階。 |

通過標準為指定內部像素誤差 <= 1 channel（gradient 為範圍檢查）。瀏覽器另測 5 Skin 真實點擊、切換後鍵盤、超出 track 的拖曳及無未捕獲例外。`core_results.json`、`browser_results.json`、`gallery.png` 是證據。實驗使用 Canvas sRGB、瀏覽器文字；Layer 使用全畫面暫存，非效能實作。不含 WGSL、HDR、字形塑形、原生 GPU／OS 視窗，未接 v0.2 Parser。ControlPair 本身是兩個參考控制項的語意實作，不代表已證明所有控制項可以零原生程式碼實現。

### 2.2 Token 研究結果與解讀

同一 UI tree、共享 Theme 和 catalog 的本地 BPE 測量：JSON 4490、XML 3584、S-expression 2998、Function 2845、AUL 2178。AUL 比 JSON 少 51.5%，比 Function 少 23.4%。直接描述按鈕的代理 BPE 135 vs HTML/CSS 248（減少 45.6%），三狀態像素一致。`with` 在 256 個重複按鈕時 2719 vs 6030（54.9%）。1000 節點單屬性 Patch 15 vs 18661 完整重寫，對比局部行替換 34 也減少 55.9%；不能只以不公平的整份重寫為基準。三個小型 Demo 引入元件後 v0.2 合計反增 5.6%，共用 Behavior 單次反增，64 次才減少 16.8%。因此提供漸進式抽象，而非強迫拆分。

本環境沒有 `tiktoken` 或 Rust toolchain，以上均是代理 BPE，不能等同 GPT／Codex 計費或宣稱全市場最佳。最新一輪沒有新增 Token 比較。正式驗收應使用目標 tokenizer、等價 IR、相同元件及樣式庫、相同模型與工具，計入 schema／文件／修復／查詢成本（見 §12）。

## 3. 已定案的架構原則（ADR）

| ADR | 決策 | 理由 |
|---|---|---|
| 001 | 獨立共用 UI Core | Desktop、Editor、Game 不分裂，玩法不得污染底層 |
| 002 | Retained Mode＋穩定 identity | 保留 Focus、動畫、輸入與 UI state |
| 003 | Authoring 與 Runtime 分離、單一 canonical typed IR | AI、視覺編輯器、Rust API 共享語意，允許不同前端 |
| 004 | AUL 縮排語法＋Schema-driven semantic controls | 避免重複欄位，保留明確型別及 escape hatch |
| 005 | Component／Behavior／Skin 組合 | 同一行為可換整個視覺結構；新 Widget 不改文法 |
| 006 | Layout／Paint／Hit／Composite 分離 | 不規則 UI 與發光不影響命中及排版 |
| 007 | Backend-neutral Display List／Render Plan | Reference backend 可驗證 GPU 實作；Renderer 不認識 Widget |
| 008 | Authoring Patch、Revision、Undo、Inspect | 安全局部修改、可診斷及回歸 |
| 009 | Typed command and binding boundary | UI 不越權修改 host，無任意 eval 或直接執行 shell |
| 010 | Token／視覺／行為／效能皆為驗收維度 | 不能用犧牲畫面、功能或維護性換取短語法 |
| 011 | 漸進式 egui 遷移及既有內容相容 | 不中斷現有專案，先用功能對等驗收 |
| 012 | 原生後端採可替換成熟演算法 | 自研架構，不重新發明字形塑形或 OS API |

上述 ADR 應保持；以下 §4–11 的 API 細節是有明確預設的實作契約，可依原生實驗在 ADR 中提出修訂，不能默默變更已驗證語意。

## 4. 模組與資料所有權

推薦邏輯分層（可先用少量 crate，不強制拆成一堆 package）：

```text
AUL / Visual Editor / ACL / Typed Rust API
               ↓
Authoring Document → Compiler → Compiled Template IR
               ↓                       ↓
     Revision / Persistence       Reconciler
                                        ↓
 Host Model ↔ Command / Binding → Control + Visual Instances
                                        ↓
     Event / Gesture / Layout / Animation / Invalidation
                                        ↓
               Resolved Tree → Display List → Render Plan
                                        ↓
                  wgpu / Reference Backend / Platform
```

建議 package：`axiom-ui-core`（IR、identity、state、event、layout contract）、`axiom-ui-authoring`（AUL、compiler、patch、inspect）、`axiom-ui-render`（display IR、wgpu）、`axiom-ui-platform`（winit、IME、accessibility）、`axiom-ui-widgets`、`axiom-ui-themes`、`axiom-ui-axiom-adapter`（名稱由現有 repo 決定）。Editor 依賴上述組件；UI Core 不依賴 Axiom Runtime、Editor、Combat。CI 應檢查 workspace 依賴方向，並可編譯不含 Axiom Game Runtime 的 standalone UI sample。

| 資料層 | 權威來源／生命週期 |
|---|---|
| Author Document | 持久化、版本化；author IDs、元件與樣式定義、原始碼映射 |
| Compiled Template | 由 compiler 生成，可重建；型別、expression bytecode／AST、bindings、source map |
| Host Model | host 擁有；遊戲狀態、資產、應用資料，不與 UI 私有 state 混用 |
| Control Instance | keyed mount→unmount；語意角色、state、Focus、behaviors、writable refs |
| Visual Instance | Skin template 產生；可替換；不擁有業務資料、不能任意改 action |
| Derived Cache | Layout、Paint、Hit、Display List、GPU handle 可重新計算 |
| Platform Surface | OS window、offscreen target、world surface；平台及 GPU 生命週期 |

Authoring 不等於 runtime input。作者 Undo 不應回退遊戲存檔；host command 的 Undo 由 host 決定；局部 text editing undo 是控制項狀態，必須明確區分。

## 5. AUL 語言與 Canonical IR

### 5.1 最小文法與規則

AUL（Axiom UI Language）為 text authoring frontend。保留 Node、Property、Binding、Action、Component、Style、Behavior、Animation 等一般化機制，不為每個 Widget 發明 keyword。以下文法為 v1 候選骨架，Rust Parser 必須與完整 IR/schema fixture 一起定案。

```ebnf
file        = [theme-use], {definition}, root-node ;
node        = type-name, {modifier}, [':', NEWLINE, INDENT, {statement}, DEDENT] ;
modifier    = id | class | positional | property | binding | action | flag ;
id          = '#', identifier ;
class       = '.', identifier ;
property    = path, '=', typed-value ;
binding     = '@', model-path | '<->', writable-path ;
action      = '->', command-ref ;
statement   = node | property-line | repeat | condition | event | scoped-style ;
```

採兩空格縮排，禁止 tab；UTF-8、LF/CRLF；`//` 註解；字串用雙引號與 escape；`#abcdef` 作為屬性 RHS 的 hex color，`#id` 作為 Node modifier，不能用 `#` 當註解。具名屬性可用於全部 Schema 暴露的欄位；常用縮寫 `w/h/bg/pad` 僅為 alias，canonical IR 儲存正式 property ID。位置參數由元件 Schema 定義，禁止靠名稱猜測。`fill/center` 等旗標有明確 context 和型別；未知、重複或衝突屬性拒絕並附 source span。複雜 expression 用括號界定；禁止隱式的跨行解析歧義。`with` 必須在同語意規則下展開，不隱藏不同預設。元件及樣式依賴循環拒絕。

```aul
use Studio
Window #editor "Axiom":
  MenuBar @editor.commands
  Dock fill:
    Pane #hierarchy "Hierarchy" w=240:
      TreeView @scene.entities
    Pane #inspector "Inspector" w=320:
      PropertyGrid @selection
```

```aul
component PropertyRow(label:text, value:ref<float>):
  Row gap=4:
    Text @label w=96
    NumberInput <-> value fill

style Primary:
  bg=$accent radius=2
  hover bg=$accentHover
  pressed scale=.98
  transition scale 150ms

Row:
  with Button .Primary h=24:
    "Apply" -> settings.apply
    "Reset" -> settings.reset
```

上例為目標語法，`Pane`、`PropertyGrid` 是 catalog，不是文法特殊 case。另需支援 slots、參數預設、typed binding、keyed for、if、動畫與 material reference。語言完整表達能力必須可透過通用具名欄位或 typed API 取得。可接受低階顯式表達比簡寫長，不得為壓縮 Token 刪除能力。

### 5.2 IR 型別及 Schema

必要資料：`schema_version`、`document_id`、`revision`、定義表、節點穩定 author ID、kind/type ID、properties、ordered style references、binding AST、typed command refs、children、behavior refs、skin refs、source span。Runtime instance identity 不直接序列化成 author ID。每個 property 註冊 type/default/inheritance/validator/animation mode/dirty phase/serialization。型別至少包括 Bool、Int、Float（finite）、String、Enum、Color、Length（logical px/percent/auto/fr 適用範圍）、Vec2/Vec3、Insets、Rect、Transform、PathRef、AssetRef、Duration、List/Record/Optional、TypedRef、Expression、ActionRef。禁止以未檢查字串表示所有資料。明確區分 local literal、binding、state rule、animation overlay。

Compiler 步驟：lex → parse／source span → symbol resolve → type check → template expansion → canonical normalization → validate references／cycles／limits → compiled template。穩定排序及 deterministic canonical export；不得藉由排序破壞 paint/children/style 的語意順序。必須有 grammar 與 round-trip fixture。Author IR 作持久化權威的預設方案：由 IR 產生 deterministic AUL，保留原檔或 source map；若要承諾 lossless comments，改採 CST 並寫 ADR。不得讓兩種格式同時成為彼此不同步的權威。

## 6. Control、Visual、Skin、Component、Behavior

### 6.1 Control/Skin 契約（關鍵）

Control 宣告語意角色、狀態型別、Action、focusability、鍵盤語意、accessibility metadata、必要 slot／part contract。Skin 是 visual template、layout、paint、state styles、hit region 與 coordinate mapping。Skin 可任意更換子結構，不得偷偷改變 host action 或 control state schema。Visual 可以用 semantic event slot（activate/adjust/open/select）連接行為，而非綁死 `thumb` 的繪圖 Node ID。允許不同操作幾何（水平、垂直、極座標），須明確提供 normalization function、合法範圍及 clamp／seam policy；相同 logical value 應產生相同語意事件。外觀、focus ring、disabled state、hit region 必須可查詢。

```aul
control Slider:
  role=slider
  state value:float=.4
  behavior AdjustNormalized
  slot adjust role=slider

skin ArcaneSlider for Slider:
  slot adjust:
    shape=circle(54)
    mapping=angle(-150deg,-30deg)
  // arbitrary visuals bound to the semantic value
```

示例非已實作 grammar。正式 Skin 更換先驗證 slot、角色、型別、資產、mapping；失敗無副作用。成功時維持 Control identity、state、logical focus；舊 visual instance 卸載，取消屬於其的 pointer/gesture，釋放資源，舊事件不可落到新 visual。尚未提交的 gesture edit 依 Behavior policy 取消；已提交 host model 不被 Skin swap 隱式回滾。Accessibility tree 跟隨 semantic Control 而非僅靠繪圖圖元。生產級 Tab/IME/無障礙仍待測。

### 6.2 Behavior 與可組合控制項

先提供 pure expression 和有限命令 IR（set、emit、transition、request_capture、release、animate、query），支援可重用 Behavior、具型別參數、每個 Behavior instance 私有狀態、明確讀寫範圍。不得用任意 JS eval、Rust source injection 或隱式 host mutation。事件中的 state 更新先 draft、驗證、commit；同一 transaction 中的非法型別、非有限數、無效引用及必要 geometry validation 應原子回滾。host 外部副作用在成功驗證後由 command bus 發送；外部不可回滾動作不得宣稱受 UI undo 保護。資源、AST 深度、loop、command count、time budget 有可設定上限；不可信內容需隔離及安全審查。Rust extension 透過註冊表支援新 primitive、behavior、layout、material，未知 extension 明確診斷。

新 Widget 優先由 Tree、Layout、Transform、Geometry、Paint、Composite、State、Binding、Event、Behavior、Animation、Surface 組合。複雜文字編輯、Docking、可及性、native platform 可採成熟原生服務；不是強制所有演算法用 DSL 表達。驗收新 Widget 不能修改 Parser 或通用 Renderer 只為識別該名稱。

## 7. Runtime 語意、資料流及交易

### 7.1 Identity 與 lifecycle

`InstanceId = (document, component instance scope, typed repeat key path, author node id)`；不得以 mutable list 的 index、顯示文字或記憶體指標作持久 key。對同 ID、同 Control kind/schema 相容的 reconcile 保留 local state、focus 與 active capture（若 visual target 仍存在）；kind/不相容 schema 更換需重置或走 migration。重複 key 拒絕更新；卸載時先取消 pointer/gesture、blur，再 child-first unmount；mount parent-first。任何 invalid transaction 不得留下幽靈 Focus、半套 capture 或重複 ID。可隱藏與卸載需不同語意：hidden 可保留 state，但不得接受 hit；需要 release 的規則須明確。Virtualized instance 回收不是資料刪除。

### 7.2 Binding、Property、Animation

預設優先序：default < theme < scoped/ordered named styles < local < evaluated binding < interaction state < animation overlay。繼承只限 schema 指定的屬性；命名樣式按宣告順序後者勝出；局部作用域明確，避免任意全域 CSS selector 造成來源追蹤困難。候選 active state 順序 normal < selected < hover < focus < pressed < disabled；focus-visible 等安全／可及性裝飾應為獨立 property channel；disabled 抑制互動，不因 animation 而重新啟用。此多狀態順序屬待整合驗收的預設，不是前版已完整驗證。

Binding 為反應式 value source；`@` 單向，`<->` 僅能指向 host 授權的 writable ref，提交具型別 command 後由模型反映，禁止兩邊 setter 無限循環。依賴圖明確追蹤，cycle 拒絕或需顯式延遲節點（首版拒絕）。多次寫入合併至同一更新邊界。動畫為獨立 overlay，replace/add/multiply 依 property 型別註冊；overlay 結束／取消顯露最新 base。預設同 property 動畫按 (priority, insertion sequence) 穩定排序；replace 後 add/multiply 按順序套用；非數值類型需專用 interpolation。Transition 中斷取目前呈現值重新定目標，spring 應保留合理速度；時間來源區分 UI real/unscaled time 與 game simulation time。動畫不能直接污染 author／host 值。要求 time stepping、replay、pause、retarget、reversal、unmount、hot reload、相衝突 overlay 的測試。實際 animation engine 尚待專案驗證。

### 7.3 Event、Gesture、Focus

輸入規範化 → Hit 或 capture owner → capture(root→parent) → target → bubble(parent→root) → default action/commands → commit → bindings → layout/paint → present。dispatch path 以事件開始時快照固定；結構修改排隊在安全邊界執行；stopPropagation 與 preventDefault 分離。Pointer Capture 按 surface/pointer ID 擁有，pointer cancel、focus loss、unmount、surface destroyed、skin replacement 正確釋放；不能被其他 pointer 偷走。鍵盤、手把、觸控統一成具型別輸入，語意操作不依賴特定物理按鍵。

Gesture arbitration：recognizer 狀態 Possible/Accepted/Rejected/Canceled；同 conflict group 確定性仲裁，明確 priority、compatible simultaneous、capture ownership；未決定時不得讓 Click 與 Drag 都提交業務動作；DoubleClick／LongPress 與 Scroll/nested drag 需定義時間與 logical distance threshold，使用可注入時鐘。先固定 Click/Drag/Scroll/Cancel，後擴充多點、長按、雙擊；不得靠隱式 handler 註冊順序。焦點管理每 Surface 有 focus scope／modal trap／restore；Shortcut routing 從 focus scope、document 到 app；文字輸入、IME、選取及 native shortcuts 優先權需要明確測試。

### 7.4 Authoring／Patch／Inspection

所有持久修改明確 scope：document node、component definition、style definition、instance override；runtime-only debug edit 與 host state command 是另外 API。命令以 document ID、base revision、typed operation、schema version、stable target ID 驗證。支援 set、insert、remove、move、bind、style edit，提交前檢查引用、權限、cycle、型別；整筆交易原子生效；Undo／Redo 產生新 revision 而非回退 counter。保存需原子落盤與 schema migration，重新開啟能回放，失敗時舊 revision 不變。作者修改可持久化，短暫 skin runtime swap 不等於作者修改。

```aul
patch document rev=12:
  set #inspector w=340
  move #console parent=#bottom index=0
  remove #legacy
```

AI API 至少：tree(depth,limit,cursor)、find、inspect(id)、style(computed,provenance)、why(layout/binding/visibility)、event trace、capture、diff、patch、undo、test、profile。回傳 bounded typed diagnostics、source span、revision、layout／paint／hit bounds、state、dependency、dirty reason、visible range，支援 deterministic replay。不允許查詢 API 隱式修改資料。兼容既有 Axiom ACL、Scenario、Observation；UI Action 應走與一般輸入同一 typed command route。

## 8. Layout、座標、虛擬化、更新模型

Layout Space、Local Space、Canvas／Domain Space、Surface Space、physical Screen Space、3D World Space 必須明確。2D affine parent × local；hit 反矩陣轉換、reverse paint order、祖先 clip；singular transform 不可 hit。Layout Bounds、Paint Bounds、Clip Shape、Hit Shape 相互獨立，shadow/glow 不擴大點擊區；shape hit 須有 fill rule、edge policy、stroke／alpha hit 選項。3D surface 由 host 提供投影／ray mapping、occlusion 和 input ownership，不能由 UI Core 假定遊戲 camera。

Layout protocol：`measure(constraints, children/intrinsics) -> size`、`arrange(rect, children) -> placements`，純運算、可註冊 algorithm；支援 min/max、auto、percent、intrinsic content、logical units、alignment、overflow；Flex/Block/Grid（可採 Taffy）、Absolute/Anchor、Stack、Dock；後續 domain mapping、Radial、Path、Constraint。Constraint 首版限明確 DAG／parent-relative；循環、無解或不確定約束提供診斷，不得無限重算。文字 shaping／intrinsic measurement 需與 glyph render 使用同樣字型與方向。RTL、多語言、DPI、巢狀 scroll、responsive container 必須有 fixtures。自訂排版不得新增 Parser keyword；Timeline／Chart／Node graph 用 domain→layout mapping，資料不因 zoom 改變。

Virtual provider 介面：count、stable key、item/range、optional async updates、estimated/measured size。固定高度先落地，保留 first visible key＋offset、選取與 focus；若正在 edit 的 row 離開 viewport，指定 pin/commit/cancel policy；變高／async 後續驗收。100,000 筆資料不等於建立 100,000 Visual Nodes。固定列高 24、viewport 480、overscan 3 的原型目標最多 27 Row 實例（含部分列）。

Dirty flags 分離 Structure、Measure/Arrange、Transform、Paint、Composite、Hit、Accessibility、Binding。Property registry 決定 invalidation；依賴圖追蹤，合併同 frame 變化。固定尺寸內數字更新不需重排整棵樹；若文字 intrinsic size 改變則應傳遞必要 layout invalidation。Transform 動畫與 opacity 可在不重排的情況更新。禁止以減少更新數量而犧牲正確性；與 full recompute oracle 做結果等價測試。效能門檻見 §12。

## 9. Backend-neutral Rendering IR 與 GPU 規格

### 9.1 Display List 契約

UI 層只輸出 resolved geometry/style、glyph runs、texture/material refs、clip/layer graph、transform、順序、bounds。Renderer 不讀 AUL、Widget、host state、CSS。首版採樹狀 command 或嚴格平衡的 push/pop stack；可驗證後 lowering 至 render graph。所有 command 帶 schema version，資產 handle 有 generation/lifetime；未知 op 拒絕並報錯而不是默默跳過。

```text
Group { matrix, children }
Clip { shape, rule, children }
Layer { bounds, opacity, blend, mask?, filters[], children }
DrawGeometry { shape/path, fill, stroke, AA }
DrawGlyphRun { font_handle, glyph_ids, positions, color }
DrawImage { texture, src_rect, dst_rect, sampling, nine_slice? }
DrawMaterial { mesh/shape, material_id, typed_uniforms, resource_refs }
DrawExternalSurface { surface_handle, src/dst, color_profile, sync }
```

以上是 target ABI；v0.5 僅實作 rect/circle/polygon/text/gradient/arc、Group、Clip、Layer；未完成其他指令及完整 validator。可重用 shape/gradient/shadow registry，GPU material 不得擁有 UI input handler。Layer 必須先合成子內容、再 mask/filter/opacity/blend；filter/mask 的具體順序首版規定：isolated children → content filter → mask → group opacity → blend into parent；backdrop filter 是顯式讀取之前 parent backdrop 的 pass，不能讀未初始化 texture。Clip 限制父子顯示與 hit；非 rectangular clip 可用 stencil/mask；shadow 不改 layout/hit。Offscreen layer 要依 paint bounds 含 filter 擴張分配，避免全畫面 N 層暫存；batch 不能改 paint order 或跨越依賴 barrier。

### 9.2 色彩、文字、GPU 資源

使用明確 color profile、premultiplied alpha、texture format 與轉換。v0.5 fixtures 為 browser sRGB 合成，不可把 sRGB 的 [255,127,127] 當作 linear-light renderer 的唯一正解。建議 production UI 使用 linear premultiplied 內部計算、sRGB decode/encode，提供明確的 compatibility profile 重放 sRGB fixtures；對 linear/HDR 另建 golden fixture（半透明純紅 over white 線性混合後 sRGB encode 約 [255,188,188]）。各 blend mode 定義其色彩域，文件化 tone mapping、HDR UI white level 與後處理順序。GPU device loss、resize、surface change、external texture sync／ownership、asset release 均須處理。

文字：字形 shaping、fallback、Unicode／CJK、bidi、grapheme cluster、selection、caret、字體度量與 DPI subpixel；glyph atlas lifecycle 與 cache budget；不得把一 Unicode codepoint 當一可編輯字元。圖形：rect/roundrect、gradient stops、path fill rule/stroke/caps/joins、SVG import、9-slice、mask、shadow、filter、custom WGSL、offscreen、world-space UI；粒子以 generic external draw/material/particle provider 擴充，不為單一遊戲做核心邏輯。

## 10. 控制項及視覺驗收範圍

| 階段 | 通用控制項／操作 |
|---|---|
| P0 | Button、Text、Image、Input、NumberInput、Slider、Toggle、ComboBox、Row/Column/Grid/Stack、Scroll、Popup、Modal、MenuBar、Menu、Toolbar、StatusBar、Splitter、Dock/Tab、TreeView、PropertyGrid、Focus、鍵盤、Clipboard、IME、DPI |
| P1 | Table/List virtualization、TreeTable、multi-select、drag & drop、數值拖曳、ColorPicker、NodeGraph、Timeline、CurveEditor、floating panes/multi-window、Accessibility、響應式與 localization |
| P2 | Material／Mask、Backdrop blur、動畫層／粒子、World-space UI、3D RenderTexture、HDR、touch/gamepad navigation；其中 AAA 核心視覺切片在 P0–P1 提早驗證 |

不是每一項都進核心。Editor 的 Inspector、AssetBrowser、Gizmo、Profiler panel、專案命令在 Editor adapter；RPG inventory、角色頁、技能輪盤資料、遊戲規則在 Game project 或 widget plugin。Tree、Dock、Layout、hit、gesture、typed schema editor、generic radial control 可以是共用庫。Dock workspace 可序列化為 Split(axis,ratio,children)／TabGroup(selected,panes)／Floating(surface,bounds)，校驗唯一 pane ID 與 tree 不循環；拖曳 preview、drop zone、取消／restore、浮動跨視窗須測。

預設 Studio theme（視覺起點，不是不可調整的規範）：logical font 12–13、toolbar 28–32、Tree row 20–24、Inspector row 22–26、1 logical px separator（高 DPI 對齊 physical pixel）、radius 0–3、base gap 4、局部高亮，陰影集中浮動視窗。避免大面積卡片、超大圓角、大字與每個操作使用獨立色塊。Classic／Studio／Modern／Fantasy／Graphic 必須可改結構，而非只改 palette。原生 theme 如需平台細節可經 adapter，不強制使用 native Widget。

## 11. Axiom 整合與遷移策略

1. 先建立獨立 Rust crate、headless compile/validate/inspect、basic surface，不修改既有 `ui.document` 行為。審查既有 runtime API 及 wgpu version，固定測試 commit。
2. 透過 adapter 讓舊 UI documents lowering 到 typed IR；不支援功能逐項列明；保留 egui fallback，新增 backend selection，確保 Editor/Game/Headless 都用同一份 command schema。
3. 將 Editor 一個獨立 panel（Hierarchy 或 Inspector）遷移並對照舊互動及新視覺，再加入 docking、viewport、workspace persistence。UI framework 不包含遊戲特定 Component；Inspector 由 Typed Schema 驅動，editor-specific widgets 由 editor crate 註冊。
4. Game UI 可分批切換，透過 ExternalSurface 組合 camera texture，正確處理 input capture、game pause 時 unscaled UI animation 與 compositing。舊內容的 save、scene、replay 不因遷移破壞。
5. 所有 Demo／樣式庫應在 examples 或 package 中，CI 新增依賴檢查。原生與舊 backend 可並存直到驗收完成；使用者確認後方可移除 egui。保留 rollback feature flag 及 migration guide。

## 12. 驗證條件與研究收斂 Gate

`CONFORMANCE.csv` 是最小可追蹤驗收表；每個 ID 必須提供命令、fixture、預期值、實際結果、commit SHA、平台與輸出路徑；狀態分為 Reference-pass、Native-pass、Pending、Fail、Blocked。不得以「功能能啟動」代替行為等價、錯誤測試與視覺驗收。前版通過之 fixture 必須移植到 Rust，而非僅展示 JS 結果。CI 自動執行 headless、unit、IR equivalence、property test、render fixtures；原生 UI/OS、視覺品質及 Accessibility 另有人工或平台測試紀錄。

### 12.1 必測情境（產品驗收而非 Widget 數量）

| 情境 | 具體互動、預期結果 |
|---|---|
| Desktop/Unity Editor | 可拖 Dock/Tab、Splitter、保存重開工作區；Hierarchy 搜尋、Shift/Ctrl 多選、Inspector 編輯與 Undo、ContextMenu、快捷鍵；拖曳期間無 capture leak，Scene RenderTexture 正確，視覺不呈現原型卡片感 |
| 獨立 Qt-like File Explorer | 不依賴遊戲 Runtime；Tree/Table、排序、拖曳、選單、浮動／Modal、剪貼簿、中文/日文 IME、DPI、鍵盤導覽及資料一致 |
| CSS Dashboard | Flex/Grid/responsive 320/768/1440 logical width；不溢出／裁切文字；chart、binding、scroll、複用樣式與主題 |
| Game UI | 同套 framework 實現非矩形選單、Skin、9-slice、Mask、Material、Glow、動畫、角色 RenderTexture、手把導航；缺角點擊落到下層，特效不擴大 hit，切換中無狀態跳變 |
| Graph／Timeline／設計畫布 | pan、pointer-centric zoom、drag、連線、time scrub、nested transform、selection；縮放不改原始 domain 資料 |
| 大資料／HMI | 100k 虛擬列，插入與排序後保留 anchor、selection/focus；120Hz 資料輸入時 UI 依需要更新，不能全樹重建；核對 dirty counter 與 frame cost |
| 未見案例 | 另選至少 2 個非既有 Demo（如 curve editor／radial color picker），只用 generic registry/component/behavior/material/layout extension 實作；若必須改核心，記 ADR 並重新跑相關 gate |

### 12.2 視覺驗收

- 固定 font file／version（包內勿附授權不明字型）、viewport、DPI、色彩域、時間 seed、render capture pass。記錄平台、driver 和 backend。先使用 reference fixtures 驗證 geometry、clip、mask、layer alpha、blend、gradient 的指定內點與全圖（明確 AA 邊界容差）；原生 sRGB profile 內點每 channel <= 1 的建議門檻，linear profile 依數學 fixture。禁止將不同 color space 的 golden 強行像素相等。
- 同一 backend 不改視覺的重構應 screenshot exact match；不同文字 rasterizer／GPU 允許事前約定的差異。初始建議：非文字幾何內點嚴格驗證，邊緣 mask 以 1 physical pixel 容差、layout bounds <= 1 logical px；文字另外測 glyph cluster、行基線、overflow。事前凍結容差，不能看到失敗才隨意調高。
- 100/125/150/200% DPI、light/dark、CJK 及 RTL、hover/focus/pressed/disabled、Modal/Popup、動畫三時刻及中斷。提供 baseline、actual、diff、node bounds。至少人類審查 Classic、Studio、Modern、Fantasy、Graphic 及 AAA showcase。以對齊、字體、資訊密度、邊框、層級、互動連續性做 rubric；專業視覺不是單純 pixel diff，最終需使用者批准。不得把預製整張畫面當 UI。

### 12.3 效能驗收（建議初始工程預算，原生待校準）

選定專案實際 target desktop，記錄 CPU/GPU/RAM/driver、build release、resolution、refresh、DPI；warm-up 後固定工作負載至少 600 frames，報 median/p95/p99 CPU layout/paint/submit、GPU timestamps、memory、draw calls、offscreen bytes、dirty counters；GPU timestamp 不支援時明確標示。初步以 1080p/60Hz、UI CPU update p95 <= 2 ms、UI GPU p95 <= 3 ms 作建議目標，非實測結果；Project lead 可依硬體及畫面複雜度在測試前重新核准預算。完整遊戲的 frame time 另計。測試 100k data/可見固定 Row <=27（24px、480px viewport、overscan=3）、10k mounted nodes 的局部更新、1k 動畫、120Hz telemetry、反覆 mount/unmount、resize 與 device loss；不容許持續 resource leak。以 full recompute 作正確性 oracle，記錄 invalidated nodes；只變固定尺寸 leaf paint 的測試不得重跑無關 sibling layout。比對原 egui 工作負載及同等效果，而非不同功能量的 FPS。

### 12.4 Token 與 AI 任務驗收

相同 UI 任務、相同 catalog/theme/assets、等價 IR 和語意測試；比較 AUL、compact JSON/XML/function、常見 HTML/CSS 或 QML，以及 Codex 正常局部編輯。以實際目標 tokenizer（記錄名稱與版本，如可用 `o200k_base`、`cl100k_base`；勿假定是 Codex 計費 tokenizer），記錄 prompt/input/output、schema discovery、retrieval、patch、repair、tool output、總成本；分冷啟動、warm reuse。至少 Editor、Dashboard、Game、Graph／Timeline、Data table，建立／局部修改／診斷任務各重複 5 次（建議 10 次以上），同模型、上下文、工具限制，報成功率及 median/p95 tokens、修復次數、畫面與行為等價率。不能只比較人工最短語法或忽略元件庫成本。

初始研究目標：在等價功能下 AUL 對 compact JSON 的描述 Token 中位數減少 >=30%；與 HTML/CSS 的完整任務成本則先量測，將 30% of HTML/CSS 當 stretch hypothesis，不作硬性保證。局部 patch 的輸出與被修改節點數成長，不隨無關樹大小線性成長（10、100、1000、10000 nodes）；與正常局部程式碼編輯公平比較。AI 任務成功率不得下降；若樣本不足不宣稱統計顯著。Token 目標不得凌駕視覺、語意、可及性與安全。

### 12.5 收斂／發布條件

**架構可下放，規格不得視為已全部凍結。** 正式 v1.0 gate：同一 Rust 核心、同一 canonical IR、至少一個原生 Renderer，所有 P0 conformance 通過；兩個未見情境不需要修改 core grammar／IR schema（僅註冊 extension 可接受）；每個 required desktop/game capability 具互動、錯誤及視覺驗收；實際 Token／效能報告；完成版本化、持久化與 migration；與現有 `ui.document` 相容測試；用戶審核視覺。P1/P2 可分版本交付，但不能在缺乏其驗證時宣稱完整 Qt／CSS／AAA parity。任何 blocked 或 waived 需列明理由、風險、替代方案、責任與後續 gate。

## 13. 正式開發順序（交付里程碑）

| Milestone | 工作 | 退出條件 |
|---|---|---|
| M0 | Repo audit、ADRs、crate boundary、版本/相容策略、test runner | 記錄 SHA、現有測試綠燈，UI Core 不依賴遊戲；對應所有 conformance IDs |
| M1 | Rust AUL parser、typed IR、catalog、source map、patch、round-trip | 舊語法 fixtures 有明確 migration；錯誤精準；transaction/undo/persistence 測試 |
| M2 | Retained Control/Visual、keyed lifecycle、binding/property、event/gesture、Skin | v0.3/4/5 語意 fixtures 移植，同一 core 測五 Skin、新 Widget 不改 parser，失敗交易無副作用 |
| M3 | 原生 wgpu vertical slice、文字、layout、hit、Display List、reference renderer | standalone window；五類 render fixture＋shape/text/clip/gradient；native screenshots；基本 Button、Slider、Input |
| M4 | Desktop slice | 檔案總管/Inspector/Dock/Tab、Popup/Modal、keyboard/IME/DPI、virtualization、workspace persistence |
| M5 | Game & Web slices | Dashboard responsive；AAA 非矩形、Mask、Material、Animation、RenderTexture；原生同核心運作 |
| M6 | Incremental update、perf、AI API、Token benchmark、accessibility、migration | conformance、效能及 AI 報告、實際平台測試；未見案例 |
| M7 | Axiom Editor／Game 遷移 | egui 功能對等／fallback、現有 scenario 與 saves、native visual review；使用者核准後才移除 egui |

M1/M2 與 M3 可並行但 IR/render contract 要共同確認。不要只在 headless 寫完整系統後才看原生效果，應在每個 milestone 儘早建立可操作的垂直切片。每次 commit 附輸出證據及已知限制。不要把預研究中的版本編號當作產品版本。

## 14. 尚未解決的設計與平台風險

| 風險 | 要在專案內做的研究 |
|---|---|
| 五版 prototype 並未統一 | 以單一 Rust IR、完整 control/lifecycle/gesture/patch 統合，禁止逐行移植最新版代替整合 |
| Behavior 與 Gesture 多處理器競爭 | nested scroll/drag、doubleclick、longpress、多 pointer、deferred dispatch、作用域及副作用測試 |
| Layout 與 animation constraint | 自訂 measure/arrange、intrinsic text、DAG cycle、動畫中斷/熱更新、variable virtualization |
| GPU 色彩與合成 | sRGB vs linear/HDR、premultiplied alpha、mask/filter、external surface、GPU material 驗證及 budget |
| Desktop 平台 | IME、剪貼簿、multi-window、DPI、accessibility、floating Dock、跨視窗拖曳；需要實際 OS |
| Token | 代理 tokenizer 與實際模型可能不同；量測真實 token 與 task success |
| 安全 | typed commands、schema limits、第三方 skin/material/extension 的 trust boundary，避免執行不可信 DSL／GPU shader |

**交付結論：** 預規格研究足夠開始正式專案，最後一輪已驗證 Control/Skin 及 Display List 的若干重要語意。停止無限延長瀏覽器原型；尚未證明的部分改在真實 Axiom Rust／wgpu 環境中實作、以本契約及 conformance suite 驗收。規格可修訂，但必須留有 ADR、證據及回歸測試。最終的成功條件是：讓 AI 以精簡、可查詢、可驗證的方式製作真正專業的桌面、Web-style 與遊戲 UI，而不是只做一套外觀不同的 egui。
