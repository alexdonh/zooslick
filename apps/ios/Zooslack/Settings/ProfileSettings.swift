import PhotosUI
import SwiftUI

struct ProfileSettings: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64

    @State private var photo: PhotosPickerItem?
    @State private var isUploading = false

    var body: some View {
        AccountSettings(accountId: accountId, title: "Profile") { data in
            Section("Picture") {
                HStack {
                    ZooslackAsyncImage(accountId: accountId, url: data.avatarUrl, placeholder: "person.fill")
                        .frame(width: 64, height: 64)
                        .clipShape(RoundedRectangle(cornerRadius: 10))
                        .accessibilityHidden(true)
                    if isUploading { ProgressView() }
                }
                if data.canChangeAvatar {
                    PhotosPicker("Choose a picture", selection: $photo, matching: .images, preferredItemEncoding: .compatible)
                        .disabled(isUploading)
                    Button("Remove", role: .destructive) {
                        perform { try await app.core.deleteAvatar(accountId: accountId) }
                    }
                } else {
                    Text("Your organization does not allow changing profile pictures.").foregroundStyle(.secondary)
                }
            }
            Section("Name") {
                if data.canChangeName {
                    SavedField(title: "Display name", hint: "", value: data.fullName) {
                        try await app.core.setFullName(accountId: accountId, fullName: $0)
                    }
                } else {
                    Text(data.fullName)
                    Text("Your organization does not allow changing display names.").font(.footnote).foregroundStyle(.secondary)
                }
            }
            Section("Time") {
                Picker("Format", selection: Binding(get: { data.twentyFourHourTime }, set: { value in
                    perform {
                        try await app.core.setServerBoolSetting(
                            accountId: accountId, setting: .twentyFourHourTime, value: value
                        )
                    }
                })) {
                    Text("12-hour (5:30 PM)").tag(false)
                    Text("24-hour (17:30)").tag(true)
                }
                NavigationLink {
                    TimezoneList(accountId: accountId, current: data.timezone)
                } label: {
                    LabeledContent("Time zone", value: data.timezone.isEmpty ? "Not set" : data.timezone)
                }
            }
            ForEach(data.customFields, id: \.id) { field in
                Section {
                    CustomField(accountId: accountId, field: field)
                } header: {
                    Text(field.name)
                } footer: {
                    if !field.editable { Text("Managed by an administrator.") }
                }
            }
            if data.canChangePassword {
                Section { NavigationLink("Change password") { PasswordForm(accountId: accountId, minLength: data.passwordMinLength) } }
            }
        }
        .onChange(of: photo) { _, picked in
            guard let picked else { return }
            photo = nil
            isUploading = true
            perform {
                defer { isUploading = false }
                guard let data = try await picked.loadTransferable(type: Data.self) else { return }
                _ = try await app.core.uploadAvatar(accountId: accountId, filename: "avatar.jpg", data: data)
            }
        }
    }
}

/// A text that is saved with its button, and that follows changes from elsewhere.
private struct SavedField: View {
    let title: String
    let hint: String
    let value: String
    var keyboard = UIKeyboardType.default
    let save: (String) async throws -> Void
    @State private var text: String?
    @State private var isBusy = false

    var body: some View {
        HStack {
            TextField(hint.isEmpty ? title : hint, text: Binding(get: { text ?? value }, set: { text = $0 }), axis: .vertical)
                .accessibilityLabel(title)
                .keyboardType(keyboard)
            if let text, text != value {
                Button("Save") {
                    isBusy = true
                    Task {
                        do {
                            try await save(text)
                            self.text = nil
                        } catch { report(error) }
                        isBusy = false
                    }
                }
                .disabled(isBusy)
            }
        }
    }
}

private struct CustomField: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let field: FfiEditableProfileField

    var body: some View {
        Group {
            if field.kind == .choice {
                Picker(field.name, selection: Binding(get: { field.value }, set: { value in
                    perform { try await save(value) }
                })) {
                    Text("Not set").tag("")
                    ForEach(field.choices, id: \.key) { Text($0.text).tag($0.key) }
                }
            } else {
                SavedField(
                    title: field.name, hint: field.hint, value: field.value,
                    keyboard: field.kind == .link ? .URL : .default, save: save
                )
            }
        }
        .disabled(!field.editable)
    }

    private func save(_ value: String) async throws {
        try await app.core.setProfileField(accountId: accountId, fieldId: field.id, value: value)
    }
}

private struct TimezoneList: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let current: String
    @State private var query = ""

    var body: some View {
        List(ianaTimezones(query: query), id: \.self) { zone in
            Button {
                perform { try await app.core.setTimezone(accountId: accountId, timezone: zone) } then: { dismiss() }
            } label: {
                HStack {
                    Text(zone)
                    Spacer()
                    if zone == current { Image(systemName: "checkmark") }
                }
            }
            .tint(.primary)
            .accessibilityAddTraits(zone == current ? .isSelected : [])
        }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search time zones…")
        .autocorrectionDisabled()
        .navigationTitle("Time zone")
    }
}

private struct PasswordForm: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let minLength: UInt32
    @State private var old = ""
    @State private var new = ""

    var body: some View {
        Form {
            Section {
                SecureField("Current password", text: $old).textContentType(.password)
                SecureField("New password", text: $new).textContentType(.newPassword)
            } footer: {
                Text("Use at least \(minLength) characters.")
            }
        }
        .navigationTitle("Change password")
        .toolbar {
            SaveButton(title: "Change", isReady: !old.isEmpty && new.count >= Int(minLength)) {
                try await app.core.changePassword(accountId: accountId, oldPassword: old, newPassword: new)
                showNotice("Password updated.")
            }
        }
    }
}
