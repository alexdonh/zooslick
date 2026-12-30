import AuthenticationServices
import SwiftUI
import UIKit

/// Login flow: enter realm URL -> discover server settings -> password or SSO via ASWebAuthenticationSession.
struct LoginView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme
    @Environment(\.dismiss) private var dismiss

    var isModal: Bool = false

    @State private var serverAddress = ""
    @State private var settings: FfiServerSettings?
    @State private var email = ""
    @State private var password = ""
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State private var authSession: ASWebAuthenticationSession?
    @State private var anchorProvider = WebAuthAnchorProvider()

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Sign in to Zooslack")
                            .font(.title.bold())
                            .foregroundStyle(ZooslackTheme.textPrimary(scheme))
                        Text("Enter your Zulip organization address to get started.")
                            .font(.subheadline)
                            .foregroundStyle(ZooslackTheme.textMuted(scheme))
                    }

                    VStack(alignment: .leading, spacing: 12) {
                        Text("Organization URL")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(ZooslackTheme.textMuted(scheme))
                        HStack(spacing: 8) {
                            TextField("chat.example.com", text: $serverAddress)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .keyboardType(.URL)
                                .textContentType(.URL)
                                .submitLabel(.go)
                                .onSubmit { lookupServer() }
                                .padding(12)
                                .background(ZooslackTheme.secondaryBackground(scheme))
                                .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
                                .overlay(
                                    RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius)
                                        .stroke(ZooslackTheme.border(scheme), lineWidth: 1)
                                )
                                .accessibilityIdentifier("login_server_field")

                            Button("Continue") { lookupServer() }
                                .buttonStyle(.borderedProminent)
                                .tint(ZooslackTheme.accent(scheme))
                                .disabled(isLoading || serverAddress.trimmingCharacters(in: .whitespaces).isEmpty)
                                .accessibilityIdentifier("login_continue_button")
                        }
                    }

                    if let settings {
                        realmSection(settings)
                    }

                    if let errorMessage {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                            .padding(12)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(Color.red.opacity(0.08))
                            .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
                            .accessibilityIdentifier("login_error_label")
                    }

                    if isLoading {
                        HStack(spacing: 8) {
                            ProgressView()
                            Text("Connecting…")
                                .font(.footnote)
                                .foregroundStyle(ZooslackTheme.textMuted(scheme))
                        }
                    }

                    Divider().padding(.top, 12)
                    Button {
                        app.showContentGallery = true
                    } label: {
                        Label("Preview Content Gallery", systemImage: "doc.richtext")
                            .font(.footnote)
                    }
                    .foregroundStyle(ZooslackTheme.accent(scheme))
                    .accessibilityIdentifier("open_content_gallery_button")
                }
                .padding(20)
            }
            .background(ZooslackTheme.contentBackground(scheme))
            .navigationTitle(isModal ? "Add Organization" : "Zooslack")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if isModal {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { dismiss() }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func realmSection(_ settings: FfiServerSettings) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
                Text(settings.realmName ?? serverAddress)
                    .font(.headline)
                    .foregroundStyle(ZooslackTheme.textPrimary(scheme))
                    .accessibilityIdentifier("login_realm_name")
                Text("Zulip \(settings.zulipVersion) · Feature level \(settings.zulipFeatureLevel)")
                    .font(.caption)
                    .foregroundStyle(ZooslackTheme.textMuted(scheme))
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(ZooslackTheme.secondaryBackground(scheme))
            .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))

            if !settings.externalAuthenticationMethods.isEmpty {
                VStack(spacing: 10) {
                    ForEach(settings.externalAuthenticationMethods, id: \.name) { method in
                        Button {
                            startSSO(method: method)
                        } label: {
                            HStack {
                                Image(systemName: "person.badge.key")
                                Text("Log in with \(method.displayName)")
                                    .fontWeight(.medium)
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 10)
                        }
                        .buttonStyle(.bordered)
                        .tint(ZooslackTheme.accent(scheme))
                        .disabled(isLoading)
                        .accessibilityIdentifier("login_sso_\(method.name)")
                    }
                }
            }

            if settings.acceptsPassword {
                VStack(alignment: .leading, spacing: 12) {
                    TextField(
                        settings.requireEmailFormatUsernames ? "Email" : "Email or username",
                        text: $email
                    )
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .keyboardType(.emailAddress)
                    .textContentType(.username)
                    .padding(12)
                    .background(ZooslackTheme.secondaryBackground(scheme))
                    .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
                    .overlay(
                        RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius)
                            .stroke(ZooslackTheme.border(scheme), lineWidth: 1)
                    )
                    .accessibilityIdentifier("login_email_field")

                    SecureField("Password", text: $password)
                        .textContentType(.password)
                        .submitLabel(.done)
                        .onSubmit { loginWithPassword() }
                        .padding(12)
                        .background(ZooslackTheme.secondaryBackground(scheme))
                        .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
                        .overlay(
                            RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius)
                                .stroke(ZooslackTheme.border(scheme), lineWidth: 1)
                        )
                        .accessibilityIdentifier("login_password_field")

                    Button {
                        loginWithPassword()
                    } label: {
                        Text("Sign in")
                            .fontWeight(.semibold)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 10)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(ZooslackTheme.accent(scheme))
                    .disabled(isLoading || email.isEmpty || password.isEmpty)
                    .accessibilityIdentifier("login_submit_button")
                }
            }
        }
    }

    private func lookupServer() {
        let trimmed = serverAddress.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        isLoading = true
        errorMessage = nil
        let token = CancelToken()
        Task {
            do {
                let result = try await withTaskCancellationHandler {
                    try await app.core.serverSettings(address: trimmed, cancel: token)
                } onCancel: {
                    token.cancel()
                }
                self.settings = result
            } catch {
                self.settings = nil
                self.errorMessage = describeError(error)
            }
            self.isLoading = false
        }
    }

    private func loginWithPassword() {
        let trimmed = serverAddress.trimmingCharacters(in: .whitespacesAndNewlines)
        isLoading = true
        errorMessage = nil
        let token = CancelToken()
        Task {
            do {
                let account = try await withTaskCancellationHandler {
                    try await app.core.loginPassword(
                        address: trimmed,
                        username: email.trimmingCharacters(in: .whitespaces),
                        password: password,
                        cancel: token
                    )
                } onCancel: {
                    token.cancel()
                }
                password = ""
                app.onSignedIn(account)
                if isModal { dismiss() }
            } catch {
                errorMessage = describeError(error)
            }
            isLoading = false
        }
    }

    private func startSSO(method: FfiExternalAuthMethod) {
        let trimmed = serverAddress.trimmingCharacters(in: .whitespacesAndNewlines)
        isLoading = true
        errorMessage = nil
        let token = CancelToken()
        Task {
            do {
                let urlString = try await withTaskCancellationHandler {
                    try await app.core.startBrowserLogin(
                        address: trimmed,
                        loginUrl: method.loginUrl,
                        cancel: token
                    )
                } onCancel: {
                    token.cancel()
                }
                guard let url = URL(string: urlString) else {
                    errorMessage = "Invalid login URL."
                    isLoading = false
                    return
                }
                let session = ASWebAuthenticationSession(
                    url: url,
                    callbackURLScheme: "zulip"
                ) { callbackURL, authError in
                    DispatchQueue.main.async {
                        self.authSession = nil
                        self.isLoading = false
                        if let authError {
                            if (authError as? ASWebAuthenticationSessionError)?.code != .canceledLogin {
                                self.errorMessage = authError.localizedDescription
                            }
                            return
                        }
                        guard let callbackURL else { return }
                        do {
                            let account = try self.app.core.finishBrowserLogin(link: callbackURL.absoluteString)
                            self.app.onSignedIn(account)
                            if self.isModal { self.dismiss() }
                        } catch {
                            self.errorMessage = describeError(error)
                        }
                    }
                }
                session.presentationContextProvider = anchorProvider
                session.prefersEphemeralWebBrowserSession = false
                self.authSession = session
                if !session.start() {
                    self.isLoading = false
                    self.errorMessage = "Could not open authentication browser."
                }
            } catch {
                self.errorMessage = describeError(error)
                self.isLoading = false
            }
        }
    }
}

private final class WebAuthAnchorProvider: NSObject, ASWebAuthenticationPresentationContextProviding {
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .flatMap(\.windows)
            .first(where: \.isKeyWindow) ?? ASPresentationAnchor()
    }
}

func describeError(_ error: Error) -> String {
    if let ffi = error as? FfiError {
        switch ffi {
        case .Core(let message): return message
        case .Cancelled: return "Cancelled."
        case .Internal(let message): return "Internal error: \(message)"
        }
    }
    return error.localizedDescription
}
