//! Built-in project templates: what a project is for decides its statuses, fields and the
//! starter tasks it comes with. Code projects (the default) keep the plain defaults.

use serde::Serialize;

pub struct Starter {
    pub title: &'static str,
    pub due: Option<&'static str>,
    pub recurrence: Option<&'static str>,
}

pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub color: &'static str,
    /// Links a repository folder (code) or none (life areas).
    pub repo: bool,
    /// `(name, category, color)`
    pub statuses: &'static [(&'static str, &'static str, &'static str)],
    /// `(name, kind, options)`
    pub fields: &'static [(&'static str, &'static str, &'static [&'static str])],
    pub starters: &'static [Starter],
}

const fn st(title: &'static str, due: Option<&'static str>, rec: Option<&'static str>) -> Starter {
    Starter {
        title,
        due,
        recurrence: rec,
    }
}

pub const TEMPLATES: &[Template] = &[
    Template {
        id: "code",
        name: "Code project",
        description: "A software project linked to a repository folder.",
        icon: "git-branch",
        color: "#6366f1",
        repo: true,
        statuses: &[],
        fields: &[],
        starters: &[],
    },
    Template {
        id: "personal",
        name: "Personal",
        description: "Everyday life: errands, calls, things to remember.",
        icon: "user",
        color: "#0ea5e9",
        repo: false,
        statuses: &[
            ("Waiting", "in_progress", "#f59e0b"),
            ("Someday", "todo", "#94a3b8"),
        ],
        fields: &[],
        starters: &[
            st("Plan the week", Some("sun"), Some("weekly")),
            st("Call family", Some("sat"), Some("weekly")),
        ],
    },
    Template {
        id: "home",
        name: "Home & household",
        description: "Chores, repairs and things to buy for the house.",
        icon: "home",
        color: "#10b981",
        repo: false,
        statuses: &[("Waiting", "in_progress", "#f59e0b")],
        fields: &[
            (
                "Room",
                "select",
                &[
                    "Kitchen",
                    "Bathroom",
                    "Bedroom",
                    "Living room",
                    "Garden",
                    "Garage",
                    "Other",
                ],
            ),
            ("Cost", "number", &[]),
        ],
        starters: &[
            st("Take out the bins", Some("tue"), Some("weekly")),
            st("Clean the bathroom", Some("sat"), Some("weekly")),
            st(
                "Check smoke detector batteries",
                Some("+30d"),
                Some("every 6 months"),
            ),
        ],
    },
    Template {
        id: "health",
        name: "Health & fitness",
        description: "Appointments, medication and exercise.",
        icon: "heart-pulse",
        color: "#ef4444",
        repo: false,
        statuses: &[("Booked", "in_progress", "#3b82f6")],
        fields: &[
            (
                "Type",
                "select",
                &["Appointment", "Medication", "Exercise", "Check-up", "Other"],
            ),
            ("Where", "text", &[]),
        ],
        starters: &[
            st("Dentist check-up", Some("+60d"), Some("every 6 months")),
            st("Annual health check", Some("+90d"), Some("yearly")),
        ],
    },
    Template {
        id: "finance",
        name: "Money & bills",
        description: "Bills, subscriptions, taxes and savings goals.",
        icon: "wallet",
        color: "#eab308",
        repo: false,
        statuses: &[("Scheduled", "in_progress", "#3b82f6")],
        fields: &[
            ("Amount", "number", &[]),
            ("Account", "text", &[]),
            ("Pay to", "text", &[]),
        ],
        starters: &[
            st("Pay rent", Some("+7d"), Some("monthly")),
            st("Review subscriptions", Some("+14d"), Some("every 3 months")),
        ],
    },
    Template {
        id: "travel",
        name: "Travel",
        description: "Trips: ideas, bookings and packing.",
        icon: "plane",
        color: "#14b8a6",
        repo: false,
        statuses: &[
            ("Idea", "todo", "#94a3b8"),
            ("Booked", "in_progress", "#3b82f6"),
        ],
        fields: &[
            ("Destination", "text", &[]),
            ("Cost", "number", &[]),
            ("Booking", "url", &[]),
        ],
        starters: &[
            st("Check passport validity", None, None),
            st("Book accommodation", None, None),
            st("Pack", None, None),
        ],
    },
    Template {
        id: "learning",
        name: "Learning",
        description: "Courses, books and things to practise.",
        icon: "graduation-cap",
        color: "#8b5cf6",
        repo: false,
        statuses: &[("Reading", "in_progress", "#3b82f6")],
        fields: &[
            (
                "Type",
                "select",
                &["Book", "Course", "Video", "Article", "Practice"],
            ),
            ("Resource", "url", &[]),
        ],
        starters: &[st("Study session", Some("tue"), Some("every tuesday"))],
    },
    Template {
        id: "shopping",
        name: "Shopping list",
        description: "A quick list to tick off in the shop.",
        icon: "shopping-cart",
        color: "#f97316",
        repo: false,
        statuses: &[],
        fields: &[
            ("Qty", "text", &[]),
            (
                "Store",
                "select",
                &["Supermarket", "Pharmacy", "Hardware", "Online", "Other"],
            ),
        ],
        starters: &[],
    },
];

pub fn find(id: &str) -> Option<&'static Template> {
    TEMPLATES
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(id.trim()))
}

#[derive(Debug, Clone, Serialize)]
pub struct TemplateInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub color: &'static str,
    pub repo: bool,
    pub statuses: Vec<&'static str>,
    pub fields: Vec<&'static str>,
    pub starters: Vec<&'static str>,
}

pub fn list() -> Vec<TemplateInfo> {
    TEMPLATES
        .iter()
        .map(|t| TemplateInfo {
            id: t.id,
            name: t.name,
            description: t.description,
            icon: t.icon,
            color: t.color,
            repo: t.repo,
            statuses: t.statuses.iter().map(|s| s.0).collect(),
            fields: t.fields.iter().map(|f| f.0).collect(),
            starters: t.starters.iter().map(|s| s.title).collect(),
        })
        .collect()
}
