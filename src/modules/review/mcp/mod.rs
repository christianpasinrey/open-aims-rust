mod decisions_record;
mod ideas_decide;
mod ideas_list;
mod ideas_propose;
mod issues_submit;
mod metrics_get;
mod questions_answer;
mod questions_list;
mod reviews_decide;
mod reviews_list;
mod variants_create;

use crate::mcp::Tool;

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(decisions_record::DecisionsRecord),
        Box::new(ideas_decide::IdeasDecide),
        Box::new(ideas_list::IdeasList),
        Box::new(ideas_propose::IdeasPropose),
        Box::new(issues_submit::IssuesSubmit),
        Box::new(metrics_get::MetricsGet),
        Box::new(questions_answer::QuestionsAnswer),
        Box::new(questions_list::QuestionsList),
        Box::new(reviews_decide::ReviewsDecide),
        Box::new(reviews_list::ReviewsList),
        Box::new(variants_create::VariantsCreate),
    ]
}
