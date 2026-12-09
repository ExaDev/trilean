// expect: is not supported: a second quantifier and a lazy quantifier are not supported
use trilean_json_shape::Shape;

#[derive(Shape)]
pub struct Wrong {
    #[shape(pattern = "a*?")]
    pub name: String,
}
