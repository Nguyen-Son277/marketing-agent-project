# Mẫu hồ sơ Kho kiến thức B2B ẩn danh (SSOT + OCPRA + Guardrails)

Tài liệu mẫu này minh họa cách tổ chức Kho kiến thức công ty cho một doanh nghiệp sản xuất thiết bị B2B giả định (**Northstar Field Systems** - `northstarfield.example`) để đội agent SEO vận hành đúng khung **Decision-First (OCPRA)**, **SSOT sản phẩm**, **DLN Internal Link 8 trường** và **1-URL AI Pilot Gate**.

Sao chép từng phần dưới đây vào đúng thư mục Kho kiến thức công ty của bạn (`00-cong-ty`, `10-brand`, `30-kenh`) và thay bằng dữ liệu đã xác minh của doanh nghiệp.

---

## Phần 1 - Lưu tại `00-cong-ty/ssot-dinh-vi-va-san-pham.md`

```markdown
---
title: SSOT Định vị doanh nghiệp & Danh mục sản phẩm hiện hành
category: 00-cong-ty
tags: [ssot, dinh-vi, san-pham, b2b]
---

# SSOT - Northstar Field Systems (Cập nhật: YYYY-MM-DD)

## 1. Định vị bắt buộc (Nguồn sự thật duy nhất)
- **Vai trò doanh nghiệp:** Nhà sản xuất và cung cấp thiết bị vận hành hiện trường cho doanh nghiệp và đơn vị cho thuê thiết bị tại thị trường mục tiêu.
- **Nền tảng phần mềm đi kèm (`Northstar FleetOS`):** Chỉ quản lý đội thiết bị do Northstar sản xuất.
- **Ranh giới vai trò:** Northstar bán thiết bị cho bên vận hành, tuyệt đối không mô tả như đơn vị trực tiếp cung cấp dịch vụ bảo trì/cho thuê lẻ tại công trường.

## 2. Danh mục sản phẩm hiện hành vs Ngừng kinh doanh
| Mã sản phẩm chính thức | Trạng thái | Đối tượng mua chính | Lưu ý gọi tên bắt buộc |
| :--- | :--- | :--- | :--- |
| Northstar NF-100 Standard | Đang kinh doanh | Đơn vị mới mở rộng đội | Ghi đủ mã NF-100 |
| Northstar NF-200 Heavy Duty | Đang kinh doanh | Nhà thầu công nghiệp | Không gọi tắt dễ nhầm với dòng Legacy-90 |
| Northstar NF-300 Accessible | Đang kinh doanh | Dự án công trình công cộng | Ghi rõ phạm vi thiết kế tiếp cận riêng cho NF-300 |
| Northstar Legacy-90 | Ngừng kinh doanh | Không tạo nội dung bán mới | Không dẫn internal link bán hàng tới trang cũ |

## 3. Sổ khoảng trống dữ liệu (Data Gap Ledger)
- Giá niêm yết chi tiết theo vùng vận chuyển: `Chưa công bố công khai - yêu cầu báo giá`.
- Chứng nhận tải trọng đường bộ theo từng tiểu bang/tỉnh: `Chưa xác minh - chờ phòng kỹ thuật xác nhận nguồn`.
- Thời gian giao hàng cam kết: `Phụ thuộc cấu hình đặt hàng - không tự điền số tuần cố định`.
```

---

## Phần 2 - Lưu tại `10-brand/guardrails-va-thuat-ngu.md`

```markdown
---
title: Guardrails nội dung, Thuật ngữ & Kiểm chứng Claim
category: 10-brand
tags: [brand, guardrails, ssot, ai-qa]
---

# Guardrails nội dung & Kiểm chứng Claim

## 1. Quy tắc thuật ngữ & Đơn vị đo
- Dùng đúng hệ đơn vị của thị trường mục tiêu (ví dụ thị trường Mỹ dùng `gallons`, `inches`, `pounds`; tránh trộn hệ mét trong trang bán hàng công khai).
- Không mở rộng đặc tính của 1 model cụ thể (ví dụ `NF-300 Accessible`) thành tuyên bố tuân thủ cho toàn bộ dòng sản phẩm.
- Ghi rõ câu xuất xứ đã duyệt khi cần nêu nguồn gốc sản xuất; cấm tự diễn giải sai khác.
- Không điền con số "có vẻ hợp lý" cho trọng lượng, giá, tồn kho, bảo hành hay ROI khi sổ khoảng trống ghi `chưa xác minh`.

## 2. Bảng 6 nhãn kiểm chứng Claim trước khi duyệt URL Pilot
Mọi tuyên bố kỹ thuật/thương mại trong bản nháp phải được phân loại rõ:
1. `Đúng & có nguồn`: khớp SSOT, có dẫn nguồn nội bộ hoặc tài liệu công khai.
2. `Đúng nhưng thiếu nguồn`: cần bổ sung trích dẫn trước khi đăng.
3. `Chưa xác minh`: giữ trạng thái chờ xác nhận, không xuất bản như sự thật.
4. `Sai / lỗi thời`: gỡ bỏ ngay (đặc biệt thông số của dòng `Legacy-90`).
5. `Không khớp persona`: chỉnh lại bối cảnh và độ sâu thuật ngữ.
6. `Không có giá trị riêng`: hợp nhất vào URL đã có thay vì tạo URL trùng intent.
```

---

## Phần 3 - Lưu tại `30-kenh/seo-dln-ocpra-va-pilot.md`

```markdown
---
title: Playbook SEO B2B - Persona có bằng chứng, OCPRA & DLN Internal Link
category: 30-kenh
tags: [seo, ocpra, dln, internal-link, ai-pilot]
---

# Playbook SEO B2B - Northstar Field Systems

## 1. Persona dựa trên bằng chứng (6 lớp)
| Lớp | Ghi nhận có bằng chứng | Nguồn xác minh |
| :--- | :--- | :--- |
| Persona | Chủ doanh nghiệp vận hành đội 20-100 thiết bị | Hồ sơ CRM & cuộc gọi bán hàng |
| Jobs to Be Done | Chọn cấu hình bền, dễ bảo trì khi mở rộng đội năm mới | Câu hỏi lặp lại trong yêu cầu báo giá |
| Context | Đang so sánh chi phí vòng đời giữa dòng tiêu chuẩn và hạng nặng | Trang xem trước khi gửi form liên hệ |
| Intent | So sánh thông số, kiểm chứng cấu hình trước khi hỏi giá | Truy vấn GSC nhóm comparison/spec |
| Behavior | Xem bài hướng dẫn -> xem bảng so sánh -> kiểm tra trang model | Luồng trang đích GA4 |
| Decision State | Dịch chuyển giữa `C` (Choose) và `P` (Prove) trước khi sang `R/A` | Đối chiếu lịch sử tư vấn |

## 2. Bản đồ nhiệm vụ nội dung theo OCPRA
| Trạng thái | Nhiệm vụ trang mẫu | Offer cụ thể | CTA phù hợp |
| :--- | :--- | :--- | :--- |
| `O` Orient | Giải thích khác biệt giữa các nhóm thiết bị hiện trường | Hiểu tiêu chí chọn thiết bị theo quy mô sự kiện | Xem bảng so sánh 3 model hiện hành |
| `C` Choose | Bảng so sánh `NF-100`, `NF-200`, `NF-300` | Đối chiếu công suất và điều kiện vận hành | Xem bảng thông số chi tiết từng model |
| `P` Prove | Trang thông số kỹ thuật `NF-200 Heavy Duty` | Tài liệu cấu hình, kích thước, hình ảnh thực tế | Chuẩn bị thông số để ước tính chi phí |
| `R` Rate | Các yếu tố ảnh hưởng tổng chi phí sở hữu & báo giá | Checklist thông tin cần có trước khi nhận báo giá | Gửi yêu cầu báo giá theo cấu hình |
| `A` Act | Trang Request a Quote | Nhận báo giá và lịch giao dự kiến từ đội ngũ | Gửi form yêu cầu báo giá |

## 3. Mẫu bảng kiểm tra DLN Internal Link (8 trường)
| Source URL | Source Role | Current Intent | Next Intent | Destination URL | Destination Role | Anchor Text | Link Context |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `/blog/choose-field-unit-guide` | `O` | Hiểu tiêu chí chọn loại thiết bị | So sánh 3 model đang bán | `/compare/nf-models` | `C` | compare the current Northstar models | Đặt cuối mục tiêu chí để người đọc đối chiếu trực tiếp 3 cấu hình hiện hành |
| `/compare/nf-models` | `C` | Chọn giữa NF-100 và NF-200 | Kiểm chứng thông số tải trọng NF-200 | `/models/nf-200` | `P` | NF-200 Heavy Duty specifications | Đặt cạnh bảng so sánh giúp kiểm tra thông số đã xác minh trước khi hỏi giá |

## 4. Quy tắc 1-URL AI Pilot & Theo dõi 6 lớp
- Chỉ nhân rộng cụm nội dung sau khi 1 URL mẫu hoàn tất đủ Checklist 16 điểm, được con người duyệt và không vi phạm SSOT.
- Theo dõi 6 lớp định kỳ (`Hiện diện` -> `Thu hút` -> `Tương tác` -> `Ý định thương mại` -> `Chất lượng lead` -> `Kinh doanh`), lưu rõ `Baseline | Thay đổi | Phần giữ nguyên | Ngày đo lại` trước mỗi quyết định `Keep / Change / Wait`.
```
