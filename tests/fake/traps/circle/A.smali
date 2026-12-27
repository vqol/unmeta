.class public LA;
.super Ljava/lang/Object;
.field static n:I
.field static own:I
.method static constructor <clinit>()V
    .locals 1
    const/4 v0, 0x5
    sput v0, LA;->own:I
    sget v0, LB;->n:I
    add-int/lit8 v0, v0, 0x1
    sput v0, LA;->n:I
    return-void
.end method
.method public static show()Ljava/lang/String;
    .locals 1
    sget v0, LA;->n:I
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
.method public static test()V
    .locals 1
    invoke-static {}, LA;->show()Ljava/lang/String;
    return-void
.end method
