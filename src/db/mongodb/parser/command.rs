use mongodb::bson::Document;

#[derive(Debug, Clone, PartialEq)]
pub(in crate::db::mongodb) enum MongoCommand {
    ShowDatabases,
    ShowCollections,
    RunCommand {
        command: Document,
        admin: bool,
    },
    Find {
        collection: String,
        filter: Document,
        projection: Option<Document>,
        sort: Option<Document>,
        skip: Option<u64>,
        limit: i64,
    },
    Count {
        collection: String,
        filter: Document,
    },
    EstimatedCount {
        collection: String,
    },
    Distinct {
        collection: String,
        field: String,
        filter: Document,
    },
    Aggregate {
        collection: String,
        pipeline: Vec<Document>,
    },
    InsertMany {
        collection: String,
        docs: Vec<Document>,
    },
    Update {
        collection: String,
        filter: Document,
        update: Document,
        many: bool,
    },
    Delete {
        collection: String,
        filter: Document,
        many: bool,
    },
    Explain {
        verbosity: String,
        inner: Box<MongoCommand>,
    },
    CreateCollection {
        name: String,
        options: Document,
    },
    DropCollection {
        name: String,
    },
    RenameCollection {
        old_name: String,
        new_name: String,
    },
    CreateIndex {
        collection: String,
        keys: Document,
        options: Document,
    },
    DropIndex {
        collection: String,
        index_name: String,
    },
}
