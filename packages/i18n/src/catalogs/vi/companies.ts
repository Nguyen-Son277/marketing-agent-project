/**
 * Namespace `companies` — màn "Công ty của tôi".
 *
 * Vì sao tách khỏi namespace `company` (màn chọn công ty đầu tiên): hai màn phục vụ hai
 * tình huống khác nhau. `company.*` là lần đầu đăng nhập, chỉ có một việc là tạo công ty
 * đầu tiên. `companies.*` là quản lý về sau: danh sách, chuyển đổi, đổi tên. Gộp chung
 * sẽ khiến mỗi lần sửa câu chữ ở một màn phải đọc cả hai ngữ cảnh.
 */
export const vi_companies = {
  /* ------------------------------------------------------- tiêu đề */
  'companies.title': 'Công ty của tôi',
  'companies.subtitle':
    'Một tài khoản có thể thuộc nhiều công ty. Mỗi công ty có kho kiến thức, đội agent, ngân sách và lịch sử công việc riêng — chuyển công ty là đổi toàn bộ ngữ cảnh làm việc.',

  /* ------------------------------------------------------ danh sách */
  'companies.yours': 'Công ty của bạn',
  'companies.loading': 'Đang tải danh sách công ty…',
  'companies.empty': 'Tài khoản này chưa thuộc công ty nào. Tạo công ty đầu tiên ở khung bên dưới.',
  'companies.current': 'Đang dùng',
  'companies.switch': 'Chuyển sang công ty này',
  'companies.roleLabel': 'Vai trò: {{role}}',
  'companies.pathLabel': 'Đường dẫn',
  'companies.memberCount': '{{count}} thành viên',

  /* ---------------------------------------------------------- tạo */
  'companies.createTitle': 'Tạo công ty mới',
  'companies.createHint':
    'Mỗi công ty mới nhận đủ 11 agent và phân quyền kho kiến thức 6 danh mục. Sau khi tạo, hệ thống chuyển ngay sang công ty đó.',
  'companies.name': 'Tên công ty',
  'companies.namePlaceholder': 'Công ty TNHH An Phát',
  'companies.create': 'Tạo công ty',
  'companies.needName': 'Cần nhập tên công ty.',
  'companies.creating': 'Đang tạo công ty…',
  'companies.created': 'Đã tạo công ty mới và chuyển sang công ty đó.',

  /* ------------------------------------------------------- đổi tên */
  'companies.rename': 'Đổi tên',
  'companies.renameTitle': 'Đổi tên công ty',
  'companies.renameSave': 'Lưu tên mới',
  'companies.renameCancel': 'Huỷ',
  'companies.renamed': 'Đã đổi tên công ty.',
  'companies.renaming': 'Đang lưu…',
  /**
   * Vì sao phải nói rõ: người dùng dễ tưởng đổi tên là đổi luôn đường dẫn. Slug là tên
   * thư mục kho kiến thức trên đĩa và là khoá tra cứu tài liệu đã index, nên nó cố ý
   * giữ nguyên. Không nói trước thì đây là nguồn thắc mắc chắc chắn xảy ra.
   */
  'companies.renameSlugNote':
    'Tên hiển thị đổi được, còn đường dẫn ({{slug}}) giữ nguyên — đổi đường dẫn sẽ làm mất liên kết tới tài liệu đã index trong kho kiến thức.',
  'companies.renameNotAllowed': 'Chỉ chủ sở hữu hoặc quản trị viên của công ty mới đổi được tên.',

  /* ------------------------------------------------------ lỗi */
  'companies.errorLoad': 'Không tải được danh sách công ty.',
  'companies.errorCreate': 'Không tạo được công ty.',
  'companies.errorRename': 'Không đổi được tên công ty.',

  /* ---------------------------------------------------- thành viên */
  'companies.members.title': 'Thành viên công ty hiện tại',
  'companies.members.subtitle': 'Mời tài khoản đã được duyệt tham gia công ty, phân vai trò và gỡ quyền truy cập khi cần.',
  'companies.members.addTitle': 'Thêm thành viên',
  'companies.members.emailLabel': 'Email tài khoản',
  'companies.members.emailPlaceholder': 'dongnghiep@congty.vn',
  'companies.members.roleLabel': 'Vai trò',
  'companies.members.addSubmit': 'Thêm thành viên',
  'companies.members.adding': 'Đang thêm…',
  'companies.members.added': 'Đã thêm thành viên vào công ty.',
  'companies.members.roleUpdated': 'Đã cập nhật vai trò thành viên.',
  'companies.members.removed': 'Đã gỡ thành viên khỏi công ty.',
  'companies.members.removeButton': 'Gỡ',
  'companies.members.removeConfirmTitle': 'Gỡ thành viên khỏi công ty?',
  'companies.members.removeConfirm': 'Gỡ {{name}} ({{email}}) khỏi công ty này? Họ sẽ không còn truy cập được dữ liệu của công ty.',
  'companies.members.readOnlyHint': 'Bạn có quyền xem. Chỉ chủ sở hữu hoặc quản trị viên mới có thể thêm, đổi vai trò hoặc gỡ thành viên.',
  'companies.members.empty': 'Chưa có thành viên nào.',
  'companies.members.you': 'Bạn',
  'companies.members.errorLoad': 'Không tải được danh sách thành viên.',
  'companies.members.errorSave': 'Không cập nhật được thành viên.',
  'companies.members.needEmail': 'Cần nhập email tài khoản.',
  'companies.members.role.owner': 'Chủ sở hữu (Owner)',
  'companies.members.role.admin': 'Quản trị viên (Admin)',
  'companies.members.role.member': 'Thành viên (Member)',
  'companies.members.role.viewer': 'Người xem (Viewer)',

  /* ---------------------------------------------------- điều hướng */
  'nav.companies': 'Công ty & Thành viên',
} as const
