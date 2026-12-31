import SwiftUI

/// The times that are offered for sending later and reminders, and one of the person's own.
struct TimeChoices: View {
    let pick: (Int64) -> Void
    let chooseOther: () -> Void

    var body: some View {
        ForEach(timeChoicesList(), id: \.at) { choice in
            Button(choice.name) { pick(choice.at) }
        }
        Button("Choose a time…", action: chooseOther)
    }
}

struct ChooseTimeSheet: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    var allowPast = false
    let pick: (Int64) -> Void

    @State private var date = Date().addingTimeInterval(3600)

    var body: some View {
        NavigationStack {
            Form {
                if allowPast {
                    DatePicker("Time", selection: $date)
                } else {
                    DatePicker("Time", selection: $date, in: Date()...)
                }
            }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") {
                        dismiss()
                        // the picker shows no seconds
                        let minute = Int64(date.timeIntervalSince1970) / 60 * 60
                        pick(minute)
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}
