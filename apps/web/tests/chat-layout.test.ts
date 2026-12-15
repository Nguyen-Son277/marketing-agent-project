/**
 * Test bất biến bố cục của màn Trao đổi với Leader.
 *
 * Vì sao test đọc file CSS thay vì render giao diện: lỗi đang sửa là lỗi BỐ CỤC — khung
 * nhập tin bị đẩy ra ngoài màn hình vì `.chat` trông vào một hằng số `calc(100vh - 150px)`
 * không khớp chiều cao thật của phần đầu trang. Không test chức năng nào bắt được lỗi đó:
 * mọi thứ vẫn "chạy đúng", chỉ có điều người dùng không nhìn thấy ô nhập. Một phép kiểm
 * trên chính các quy tắc CSS là cách duy nhất bắt được nó mà không cần trình duyệt thật.
 *
 * Các bất biến ở đây suy ra trực tiếp từ yêu cầu:
 *  - khung chat nhận hết chiều cao còn lại (`flex: 1`) và được phép co lại (`min-height: 0`);
 *  - chỉ có MỘT vùng cuộn là khung tin nhắn;
 *  - khung nhập cao tối đa 30% chiều cao màn hình và không kéo giãn bằng tay;
 *  - nhánh màn hình hẹp không được đặt lại `height: auto` cho khung chat.
 */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * CSS đã bỏ chú thích.
 *
 * Phải bỏ trước khi phân tích: chú thích nằm ngay trước một quy tắc sẽ dính vào phần
 * selector, làm phép so khớp trượt — đúng cái bẫy đã làm test này đỏ lần đầu.
 */
const css = readFileSync(fileURLToPath(new URL('../src/styles.css', import.meta.url)), 'utf8').replace(
  /\/\*[\s\S]*?\*\//g,
  '',
)

/**
 * Lấy thân của tất cả quy tắc khớp `selector` (không tính media query).
 *
 * Không dùng regex DOTALL trên toàn file vì lần trước chính kiểu đó đã xoá oan mã nguồn;
 * ở đây ta duyệt từng khối `selector { ... }` ở cấp cao nhất bằng bộ đếm ngoặc.
 */
function ruleBodies(selector: string): string[] {
  const bodies: string[] = []
  // Không dùng regex DOTALL trên toàn file vì lần trước chính kiểu đó đã xoá oan mã nguồn;
  // ở đây tìm vị trí mở ngoặc rồi đếm ngoặc để lấy đúng thân khối.
  let from = 0
  while (true) {
    const open = css.indexOf('{', from)
    if (open < 0) break
    const selectorText = css.slice(css.lastIndexOf('}', open) + 1, open)
    // So khớp theo từng selector trong danh sách phân tách bằng dấu phẩy: quy tắc gộp
    // như `.hoi__pa, .hoi__pa:hover` phải được nhận là có chứa `.hoi__pa`.
    const matches = selectorText
      .split(',')
      .some((part) => part.trim().replace(/\s+/g, ' ') === selector.replace(/\s+/g, ' '))
    let depth = 1
    let index = open + 1
    while (index < css.length && depth > 0) {
      if (css[index] === '{') depth += 1
      else if (css[index] === '}') depth -= 1
      index += 1
    }
    if (matches) bodies.push(css.slice(open + 1, index - 1))
    from = index
  }
  return bodies
}

/**
 * Chỉ lấy các khối quy tắc nằm NGOÀI mọi @media.
 *
 * Cần tách vì một quy tắc cùng tên có thể tồn tại ở cả hai nơi; phép kiểm cấp cao nhất
 * phải chỉ soi bản ngoài @media, còn nhánh màn hình hẹp được kiểm riêng.
 */
function topLevelBodies(selector: string): string[] {
  const ranges: { start: number; end: number }[] = []
  const marker = /@media[^{]*\{/g
  let match: RegExpExecArray | null
  while ((match = marker.exec(css)) !== null) {
    let depth = 1
    let index = marker.lastIndex
    while (index < css.length && depth > 0) {
      if (css[index] === '{') depth += 1
      else if (css[index] === '}') depth -= 1
      index += 1
    }
    ranges.push({ start: match.index, end: index })
    marker.lastIndex = index
  }
  return ruleBodies(selector).filter((body) => {
    const at = css.indexOf(body)
    return at >= 0 && !ranges.some((range) => at >= range.start && at < range.end)
  })
}

/** Gộp mọi khai báo của một selector, để chỉ cần khẳng định một lần. */
function declarations(selector: string): string {
  return ruleBodies(selector).join('\n').replace(/\/\*[\s\S]*?\*\//g, '')
}

/** Lấy thân của khối `@media (...) { ... }` đầu tiên khớp điều kiện. */
function mediaBody(condition: string): string {
  const index = css.indexOf(condition)
  if (index < 0) return ''
  const open = css.indexOf('{', index)
  let depth = 1
  let cursor = open + 1
  while (cursor < css.length && depth > 0) {
    if (css[cursor] === '{') depth += 1
    else if (css[cursor] === '}') depth -= 1
    cursor += 1
  }
  return css.slice(open + 1, cursor - 1)
}

describe('bố cục khung chat', () => {
  it('khung chat nhận hết chiều cao còn lại và được phép co lại', () => {
    const chat = declarations('.chat')
    // `flex: 1` để nhận chỗ trống; thiếu nó thì khung chat chỉ cao bằng nội dung.
    expect(chat).toMatch(/flex:\s*1/)
    // `min-height: 0` là điều kiện bắt buộc để mục flex được phép nhỏ hơn nội dung. Thiếu
    // dòng này thì khung chat cao theo số tin nhắn và đẩy khung nhập ra ngoài màn hình —
    // đúng lỗi đang sửa, nên đây là khẳng định quan trọng nhất của file này.
    expect(chat).toMatch(/min-height:\s*0/)
  })

  it('không còn trông vào hằng số chiều cao màn hình', () => {
    // `calc(100vh - 150px)` là nguyên nhân gốc: hằng số 150px không khớp chiều cao thật
    // của phần đầu trang, nên khung chat tràn khỏi vùng nhìn thấy.
    expect(declarations('.chat')).not.toContain('100vh')
  })

  it('khung tin nhắn là vùng cuộn duy nhất', () => {
    const khung = declarations('.chat__khung')
    expect(khung).toMatch(/overflow-y:\s*auto/)
    expect(khung).toMatch(/flex:\s*1/)
    expect(khung).toMatch(/min-height:\s*0/)
  })

  it('khoá cuộn trang ở màn cao-đầy-đủ, để không có hai vùng cuộn', () => {
    expect(declarations('.app__main--cao-day')).toMatch(/overflow:\s*hidden/)
  })

  it('thẻ bao khung chat giãn hết chiều cao còn lại', () => {
    expect(declarations('.the--cao-day > .card')).toMatch(/flex:\s*1/)
    expect(declarations('.the--cao-day > .card')).toMatch(/min-height:\s*0/)
  })

  it('khung nhập cao tối đa 30% chiều cao màn hình', () => {
    const nhap = topLevelBodies('.chat__nhap textarea').join('\n')
    // `min(30dvh, 22rem)` là yêu cầu trực tiếp của người dùng. `dvh` để đúng khi thanh
    // địa chỉ trên di động hiện/ẩn, và `22rem` là trần để trên màn hình rất cao khung
    // nhập không chiếm quá nửa chỗ đọc tin.
    expect(nhap).toMatch(/max-height:\s*min\(\s*30dvh\s*,/)
    // `vh` đứng trước làm bản dự phòng cho trình duyệt chưa hỗ trợ `dvh`.
    expect(nhap).toMatch(/max-height:\s*min\(\s*30vh\s*,/)
    // Thứ tự khai báo: bản `vh` phải TRƯỚC bản `dvh`, nếu không trình duyệt cũ sẽ dùng
    // nhầm bản `dvh` mà nó không hiểu và mất luôn giới hạn chiều cao.
    expect(nhap.indexOf('30vh')).toBeLessThan(nhap.indexOf('30dvh'))
  })

  it('không cho kéo tay khung nhập vượt giới hạn', () => {
    // `resize: vertical` cho phép người dùng kéo khung nhập cao tuỳ ý, che mất vùng đọc.
    expect(topLevelBodies('.chat__nhap textarea').join('\n')).toMatch(/resize:\s*none/)
  })

  it('khung nhập không co lại khi khung tin nhắn dài ra', () => {
    expect(declarations('.chat__nhap')).toMatch(/flex:\s*0\s+0\s+auto/)
  })

  it('nhánh màn hình hẹp vẫn giữ khung cuộn cố định', () => {
    // Soi TRỰC TIẾP khối @media hẹp, không suy qua vị trí: trước đây nhánh này đặt
    // `.chat { height: auto; min-height: 60vh }`, làm mất khung cuộn cố định và khung
    // nhập lại bị đẩy khỏi màn hình. Dùng indexOf + đếm ngoặc để lấy đúng khối.
    const marker = '@media (max-width: 860px)'
    const start = css.indexOf(marker)
    expect(start, 'thiếu nhánh @media hẹp').toBeGreaterThanOrEqual(0)
    const open = css.indexOf('{', start)
    let depth = 1
    let index = open + 1
    while (index < css.length && depth > 0) {
      if (css[index] === '{') depth += 1
      else if (css[index] === '}') depth -= 1
      index += 1
    }
    const media = css.slice(open + 1, index - 1)
    const chatRule = /\.chat\s*\{([^}]*)\}/.exec(media)
    expect(chatRule, 'nhánh hẹp phải có quy tắc .chat').not.toBeNull()
    const body = chatRule?.[1] ?? ''
    expect(body).not.toMatch(/height:\s*auto/)
    // Phải giữ được khả năng co lại, nếu không khung chat cao theo nội dung.
    expect(body).toMatch(/min-height:\s*0/)
  })
})

describe('CSS thẻ chọn phương án', () => {
  it('có đủ lớp cho thẻ chọn và trạng thái đã trả lời', () => {
    for (const selector of ['.hoi', '.hoi__cau', '.hoi__pa', '.hoi__pa.is-chon', '.hoi__khac', '.hoi--xong']) {
      expect(ruleBodies(selector).length, `thiếu quy tắc ${selector}`).toBeGreaterThan(0)
    }
  })

  it('phương án đã chọn có dấu hiệu thị giác rõ ràng', () => {
    // Trạng thái chọn phải khác biệt cả viền lẫn nền, không chỉ đổi màu chữ: người dùng
    // phải nhìn ra mình đã chọn gì khi có nhiều phương án gần giống nhau.
    const chon = declarations('.hoi__pa.is-chon')
    expect(chon).toMatch(/border-color/)
    expect(chon).toMatch(/background/)
  })
})

/**
 * Structural JSX invariants for the Chat screen.
 *
 * CSS alone only works when the DOM hierarchy matches. Accidentally nesting
 * `.chat` inside an extra wrapper or placing the header inside the chat card
 * pushes the composer off-screen without tripping `tsc` or `vite build`.
 */
const chatScreen = readFileSync(fileURLToPath(new URL('../src/screens/ChatScreen.tsx', import.meta.url)), 'utf8')

describe('on-demand plan dialog', () => {
  it('moves the fixed plan table into a wide dialog', () => {
    expect(chatScreen).toContain("from '../components/Dialog.tsx'")
    expect(chatScreen).not.toContain("maxHeight: 'min(35vh, 320px)'")
    const dialog = chatScreen.slice(chatScreen.indexOf('<Dialog'), chatScreen.indexOf('</Dialog>'))
    expect(dialog).toContain('wide')
    expect(dialog).toContain('<table')
    expect(dialog).toContain('detail.tasks.map')
    expect(dialog).toContain('onClose={() => setPlanModalScope(null)}')
  })

  it('keeps the plan preview button non-executing and scoped to the active conversation', () => {
    const toolbar = chatScreen.slice(chatScreen.indexOf('className="chat__thanh"'))
    expect(toolbar).toContain("t('chat.viewPlan', { count: detail.tasks.length })")
    expect(toolbar).toContain('onClick={() => setPlanModalScope(')
    expect(toolbar).toContain('detail.conversation.id === selectedConversationId')
  })

  it('starts closed, resets on company/conversation change, and never auto-opens on SSE', () => {
    expect(chatScreen).toContain('conversationId: string } | null>(null)')
    expect(chatScreen).toMatch(/setPlanModalScope\(null\)[\s\S]*?\}, \[companyId, selectedConversationId\]\)/)
    expect(chatScreen).toContain('planModalScope?.companyId === companyId')
    expect(chatScreen).toContain('planModalScope.conversationId === selectedConversationId')
    expect(chatScreen.match(/setPlanModalScope\(\{/g)).toHaveLength(1)
  })
})

describe('chat screen structure', () => {
  it('places the conversation list hamburger button before the mode selector with accessible labels', () => {
    const toolbar = /<div className="chat__thanh">([\s\S]*?)<\/div>/.exec(chatScreen)?.[1] ?? ''
    expect(toolbar).toContain('className="chat__nut-menu"')
    expect(toolbar).toContain("ariaLabel={t('chat.listConversations')}")
    expect(toolbar).toContain('ariaExpanded={listOpen}')
    expect(toolbar).toContain('ariaControls="ds-phien"')
    expect(toolbar).toContain('<svg viewBox="0 0 24 24" aria-hidden="true"')
    expect(toolbar.indexOf('className="chat__nut-menu"')).toBeLessThan(toolbar.indexOf('className="o-chon"'))
    expect(toolbar).not.toMatch(/^\s*\{t\('chat\.listConversations'\)\}\s*$/m)
  })

  it('uses full-height page mode', () => {
    expect(chatScreen).toMatch(/<PageContainer[^>]*fullHeight/)
  })

  it('places the chat body inside the direct .card child', () => {
    const cardIndex = chatScreen.indexOf('<div className="card"')
    const bodyIndex = chatScreen.indexOf('className="chat__than"')
    const chatIndex = chatScreen.indexOf('className="chat"')
    const messagesIndex = chatScreen.indexOf('className="chat__khung"')
    const composerIndex = chatScreen.indexOf('<ChatComposer')
    expect(cardIndex).toBeGreaterThan(-1)
    expect(bodyIndex).toBeGreaterThan(cardIndex)
    expect(chatIndex).toBeGreaterThan(bodyIndex)
    expect(messagesIndex).toBeGreaterThan(chatIndex)
    expect(composerIndex).toBeGreaterThan(messagesIndex)
  })

  it('keeps the overview header outside the chat card', () => {
    const cardIndex = chatScreen.indexOf('<div className="card"')
    const planButton = chatScreen.indexOf("runWorkflowStep('plan')")
    expect(planButton).toBeGreaterThan(-1)
    expect(planButton).toBeLessThan(cardIndex)
  })

  it('maintains smart auto-scroll only when near the bottom', () => {
    expect(chatScreen).toMatch(/onScroll=/)
    expect(chatScreen).toMatch(/scrollHeight/)
  })

  it('renders the clarification card when a message has clarify metadata', () => {
    expect(chatScreen).toMatch(/message\.clarify/)
    expect(chatScreen).toMatch(/<ClarificationCard/)
  })

  it('submits structured clarification answers alongside readable message content', () => {
    expect(chatScreen).toMatch(/answers/)
    expect(chatScreen).toMatch(/api\.sendMessage/)
  })
})

/**
 * Invariants for the toolbar and on-demand conversation list overlay.
 */
describe('on-demand conversation list overlay', () => {
  it('does not render a fixed left sidebar column', () => {
    expect(chatScreen).not.toContain("flex: '0 0 250px'")
    expect(chatScreen).not.toMatch(/<div className="card" style=\{\{ flexDirection: 'row'/)
  })

  it('provides buttons to open the list and create a new conversation', () => {
    expect(chatScreen).toMatch(/t\('chat\.listConversations'\)/)
    expect(chatScreen).toMatch(/t\('chat\.newConversation'\)/)
    const toolbar = chatScreen.indexOf('className="chat__thanh"')
    expect(toolbar).toBeGreaterThan(-1)
    expect(chatScreen.indexOf("t('chat.listConversations')")).toBeGreaterThan(toolbar)
    expect(chatScreen.indexOf("t('chat.newConversation')")).toBeGreaterThan(toolbar)
  })

  it('renders the conversation list as an overlay only when open', () => {
    expect(chatScreen).toMatch(/listOpen \? \(/)
    expect(chatScreen).toMatch(/className="ds-phien"/)
  })

  it('closes on Escape and outside pointer clicks', () => {
    expect(chatScreen).toMatch(/addEventListener\('keydown'/)
    expect(chatScreen).toMatch(/addEventListener\('pointerdown'/)
    expect(chatScreen).toMatch(/removeEventListener\('keydown'/)
    expect(chatScreen).toMatch(/removeEventListener\('pointerdown'/)
    expect(chatScreen).toMatch(/event\.key === 'Escape'/)
  })

  it('excludes clicks on the panel and toggle button from outside clicks', () => {
    expect(chatScreen).toMatch(/listPanelRef\.current\?\.contains/)
    expect(chatScreen).toMatch(/listButtonRef\.current\?\.contains/)
  })

  it('closes the overlay immediately upon selecting a conversation', () => {
    const onSelect = chatScreen.indexOf('setSelectedConversationId(item.id)')
    expect(onSelect).toBeGreaterThan(-1)
    expect(chatScreen.slice(onSelect, onSelect + 200)).toMatch(/setListOpen\(false\)/)
  })

  it('preserves CSS invariants keeping the composer visible', () => {
    const body = declarations('.chat__than')
    expect(body).toMatch(/flex:\s*1/)
    expect(body).toMatch(/min-height:\s*0/)
    expect(body).toMatch(/position:\s*relative/)
    expect(declarations('.chat__thanh')).toMatch(/flex:\s*0\s+0\s+auto/)
  })

  it('constrains the conversation list overlay within the chat frame', () => {
    const panel = declarations('.ds-phien')
    expect(panel).toMatch(/position:\s*absolute/)
    expect(panel).toMatch(/max-height:/)
    expect(panel).toMatch(/width:\s*min\(/)
  })

  it('keeps empty-state copy aligned with the current toolbar buttons', () => {
    const viChat = readFileSync(fileURLToPath(new URL('../../../packages/i18n/src/catalogs/vi/chat.ts', import.meta.url)), 'utf8')
    const enChat = readFileSync(fileURLToPath(new URL('../../../packages/i18n/src/catalogs/en/chat.ts', import.meta.url)), 'utf8')
    expect(viChat).toMatch(/'chat\.emptyList'/)
    expect(enChat).toMatch(/'chat\.emptyList'/)
    expect(viChat).not.toMatch(/'chat\.emptyList':[^\n]*Bấm \+/)
    expect(enChat).not.toMatch(/'chat\.emptyList':[^\n]*Press \+/)
    for (const key of ['chat.listConversations', 'chat.closeList', 'chat.rename', 'chat.renameTitle', 'chat.delete', 'chat.deleteTitle', 'chat.deleteConfirm', 'chat.deleteTasksOption', 'chat.deleteTasksOptionHint']) {
      expect(viChat, `vi missing ${key}`).toMatch(new RegExp(`'${key.replace('.', '\\.')}'`))
      expect(enChat, `en missing ${key}`).toMatch(new RegExp(`'${key.replace('.', '\\.')}'`))
    }
  })

  it('supports renaming and deleting conversations with confirmation dialogs', () => {
    expect(chatScreen).toMatch(/t\('chat\.rename'\)/)
    expect(chatScreen).toMatch(/t\('chat\.delete'\)/)
    expect(chatScreen).toMatch(/t\('chat\.renameTitle'\)/)
    expect(chatScreen).toMatch(/t\('chat\.deleteTitle'\)/)
    expect(chatScreen).toMatch(/t\('chat\.deleteTasksOption'\)/)
    expect(chatScreen).toMatch(/api\.updateConversation/)
    expect(chatScreen).toMatch(/api\.deleteConversation/)
  })
})
